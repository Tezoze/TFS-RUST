//! Limits on unauthenticated connections (audit M1).
//!
//! - Connect rate per IP: port of TFS `Ban::acceptConnection` (`ban.cpp`, also in
//!   `reference/tvp-772/gameserver/src/ban.cpp`): more than 5 connects within 5 s, the
//!   last inside 500 ms, blocks the IP for 3 s (+250 ms per attempt while blocked).
//! - At most [`MAX_PREAUTH_PER_IP`] connections per IP that have not finished their
//!   handshake, and each handshake must arrive within [`HANDSHAKE_TIMEOUT`]
//!   (TFS `Connection` read timeout is 30 s, `connection.h` `CONNECTION_READ_TIMEOUT`).
//! - After [`MAX_LOGIN_FAILURES`] wrong passwords from one IP inside
//!   [`LOGIN_FAILURE_WINDOW`], that IP's logins are refused for [`LOGIN_FAILURE_BLOCK`].
//!   The 772 login server has its own failure lockout in the query manager; TFS has none.
//!
//! Loopback is exempt (local tools and `tools/loadgen`), and `TFS_DISABLE_ACCEPT_LIMITS=1`
//! turns every limit off for benchmarks. None of this touches game mechanics.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Unauthenticated connections one IP may hold at once.
pub const MAX_PREAUTH_PER_IP: usize = 8;
/// Time a new connection has to send its first (login/game) packet.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// Wrong-password attempts from one IP before it is throttled.
pub const MAX_LOGIN_FAILURES: u32 = 10;
pub const LOGIN_FAILURE_WINDOW: Duration = Duration::from_secs(60);
pub const LOGIN_FAILURE_BLOCK: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy)]
struct ConnectBlock {
    last_attempt: Instant,
    block_until: Option<Instant>,
    count: u32,
}

#[derive(Debug, Clone, Copy)]
struct LoginFailures {
    first: Instant,
    count: u32,
    block_until: Option<Instant>,
}

#[derive(Debug, Default)]
struct State {
    connects: HashMap<IpAddr, ConnectBlock>,
    preauth: HashMap<IpAddr, usize>,
    failures: HashMap<IpAddr, LoginFailures>,
}

#[derive(Debug, Default)]
pub struct AcceptGuard {
    state: Mutex<State>,
    disabled: bool,
}

/// Released on drop: one unauthenticated connection slot for `ip`.
#[derive(Debug)]
pub struct PreauthPermit {
    guard: Arc<AcceptGuard>,
    ip: Option<IpAddr>,
}

impl Drop for PreauthPermit {
    fn drop(&mut self) {
        if let Some(ip) = self.ip {
            let mut st = self.guard.lock();
            if let Some(n) = st.preauth.get_mut(&ip) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    st.preauth.remove(&ip);
                }
            }
        }
    }
}

fn exempt(ip: IpAddr) -> bool {
    ip.is_loopback()
}

impl AcceptGuard {
    pub fn new(disabled: bool) -> Self {
        Self {
            state: Mutex::default(),
            disabled,
        }
    }

    /// Process-wide guard shared by the login and game listeners.
    pub fn global() -> Arc<Self> {
        static G: OnceLock<Arc<AcceptGuard>> = OnceLock::new();
        G.get_or_init(|| {
            let disabled = std::env::var("TFS_DISABLE_ACCEPT_LIMITS")
                .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            Arc::new(Self::new(disabled))
        })
        .clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// TFS `Ban::acceptConnection` plus the pre-auth cap. `None` = drop the socket.
    pub fn admit(self: &Arc<Self>, ip: IpAddr, now: Instant) -> Option<PreauthPermit> {
        if self.disabled || exempt(ip) {
            return Some(PreauthPermit {
                guard: self.clone(),
                ip: None,
            });
        }
        let mut st = self.lock();
        if !accept_connection(&mut st.connects, ip, now) {
            return None;
        }
        let n = st.preauth.entry(ip).or_insert(0);
        if *n >= MAX_PREAUTH_PER_IP {
            return None;
        }
        *n += 1;
        // Keep the rate map from growing without bound.
        if st.connects.len() > 65_536 {
            st.connects
                .retain(|_, b| now.duration_since(b.last_attempt) < Duration::from_secs(60));
        }
        drop(st);
        Some(PreauthPermit {
            guard: self.clone(),
            ip: Some(ip),
        })
    }

    /// True when `ip` is still throttled for repeated wrong passwords.
    pub fn login_blocked(&self, ip: IpAddr, now: Instant) -> bool {
        if self.disabled || exempt(ip) {
            return false;
        }
        let st = self.lock();
        st.failures
            .get(&ip)
            .and_then(|f| f.block_until)
            .is_some_and(|until| until > now)
    }

    pub fn note_login_failure(&self, ip: IpAddr, now: Instant) {
        if self.disabled || exempt(ip) {
            return;
        }
        let mut st = self.lock();
        let f = st.failures.entry(ip).or_insert(LoginFailures {
            first: now,
            count: 0,
            block_until: None,
        });
        if now.duration_since(f.first) > LOGIN_FAILURE_WINDOW {
            f.first = now;
            f.count = 0;
        }
        f.count += 1;
        if f.count >= MAX_LOGIN_FAILURES {
            f.block_until = Some(now + LOGIN_FAILURE_BLOCK);
            f.count = 0;
            f.first = now;
        }
        if st.failures.len() > 65_536 {
            st.failures.retain(|_, f| {
                f.block_until.is_some_and(|u| u > now)
                    || now.duration_since(f.first) < LOGIN_FAILURE_WINDOW
            });
        }
    }

    pub fn note_login_success(&self, ip: IpAddr) {
        if self.disabled || exempt(ip) {
            return;
        }
        self.lock().failures.remove(&ip);
    }
}

/// `Ban::acceptConnection` (`ban.cpp`), times in ms as in C++.
fn accept_connection(map: &mut HashMap<IpAddr, ConnectBlock>, ip: IpAddr, now: Instant) -> bool {
    let Some(b) = map.get_mut(&ip) else {
        map.insert(
            ip,
            ConnectBlock {
                last_attempt: now,
                block_until: None,
                count: 1,
            },
        );
        return true;
    };
    if let Some(until) = b.block_until
        && until > now
    {
        b.block_until = Some(until + Duration::from_millis(250));
        return false;
    }
    let diff = now.duration_since(b.last_attempt);
    b.last_attempt = now;
    if diff <= Duration::from_millis(5000) {
        b.count += 1;
        if b.count > 5 {
            b.count = 0;
            if diff <= Duration::from_millis(500) {
                b.block_until = Some(now + Duration::from_millis(3000));
                return false;
            }
        }
    } else {
        b.count = 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip() -> IpAddr {
        "203.0.113.7".parse().unwrap()
    }

    #[test]
    fn sixth_fast_connect_is_blocked_like_tfs() {
        let g = Arc::new(AcceptGuard::new(false));
        let t0 = Instant::now();
        let mut permits = Vec::new();
        for i in 0..5 {
            let p = g.admit(ip(), t0 + Duration::from_millis(i * 10));
            assert!(p.is_some(), "connect {i} allowed");
            permits.push(p);
        }
        drop(permits);
        assert!(g.admit(ip(), t0 + Duration::from_millis(60)).is_none());
        // Still blocked a moment later; free again after the block.
        assert!(g.admit(ip(), t0 + Duration::from_millis(1000)).is_none());
        assert!(g.admit(ip(), t0 + Duration::from_secs(10)).is_some());
    }

    #[test]
    fn preauth_cap_releases_on_drop() {
        let g = Arc::new(AcceptGuard::new(false));
        let t0 = Instant::now();
        let mut held = Vec::new();
        // Space connects out so the rate limiter does not trip.
        for i in 0..MAX_PREAUTH_PER_IP as u64 {
            held.push(g.admit(ip(), t0 + Duration::from_secs(6 * i)).unwrap());
        }
        let late = t0 + Duration::from_secs(6 * MAX_PREAUTH_PER_IP as u64);
        assert!(g.admit(ip(), late).is_none(), "cap reached");
        held.pop();
        assert!(g.admit(ip(), late + Duration::from_secs(6)).is_some());
    }

    #[test]
    fn repeated_wrong_passwords_throttle_the_ip() {
        let g = AcceptGuard::new(false);
        let t0 = Instant::now();
        for _ in 0..MAX_LOGIN_FAILURES {
            assert!(!g.login_blocked(ip(), t0));
            g.note_login_failure(ip(), t0);
        }
        assert!(g.login_blocked(ip(), t0));
        assert!(!g.login_blocked(ip(), t0 + LOGIN_FAILURE_BLOCK + Duration::from_secs(1)));
    }

    #[test]
    fn loopback_is_exempt() {
        let g = Arc::new(AcceptGuard::new(false));
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..100 {
            assert!(g.admit(lo, t0).is_some());
        }
    }
}
