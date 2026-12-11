//! Lockout after repeated failed logins, per account and per IP address (audit M7).
//!
//! 772 reference: the game and login servers only relay the verdict
//! (`communication.cc` `PerformRegistration`, login codes 7 and 9; `tibia-login`
//! `connections.cc:671-676`). The rule itself is the query manager's
//! (`tibia-querymanager` `query.cc` `LoginGameTx` / `LoginAccountTx`): before the
//! password is looked at,
//!
//! - 20 or more failed attempts from the IP address in the last 30 minutes answer
//!   "IP address blocked for 30 minutes. Please wait.", and
//! - 10 or more failed attempts on the account in the last 5 minutes answer
//!   "Account disabled for five minutes. Please wait."
//!
//! Every refused attempt is recorded, a blocked one too, and a good login clears
//! nothing. The query manager keeps the attempts in a table; here they are kept in
//! memory, so a restart forgets them.
//!
//! Loopback is exempt from the IP rule (local tools, a proxy on the same host), and
//! `TFS_DISABLE_ACCEPT_LIMITS=1` turns both rules off for benchmarks.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// `query.cc`: `GetIPAddressFailedLoginAttempts(.., 30 * 60, ..)` and `>= 20`.
pub const IP_FAILURE_WINDOW: Duration = Duration::from_secs(30 * 60);
pub const IP_FAILURE_LIMIT: usize = 20;
/// `query.cc`: `GetAccountFailedLoginAttempts(.., 5 * 60, ..)` and `>= 10`.
pub const ACCOUNT_FAILURE_WINDOW: Duration = Duration::from_secs(5 * 60);
pub const ACCOUNT_FAILURE_LIMIT: usize = 10;

/// Why a login is refused before its password is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginLock {
    /// Login code 9 (`communication.cc:767-773`).
    IpBlocked,
    /// Login code 7 (`communication.cc:752-758`).
    AccountDisabled,
}

impl LoginLock {
    /// The 772 text for the client.
    pub fn message(self) -> &'static str {
        match self {
            Self::IpBlocked => "IP address blocked for 30 minutes. Please wait.",
            Self::AccountDisabled => "Account disabled for five minutes. Please wait.",
        }
    }
}

#[derive(Debug, Default)]
struct State {
    by_ip: HashMap<IpAddr, VecDeque<Instant>>,
    by_account: HashMap<String, VecDeque<Instant>>,
}

#[derive(Debug, Default)]
pub struct LoginLockout {
    state: Mutex<State>,
    disabled: bool,
}

/// Failed attempts in `attempts` no older than `window`. Older ones are dropped.
fn recent(attempts: &mut VecDeque<Instant>, window: Duration, now: Instant) -> usize {
    while attempts
        .front()
        .is_some_and(|&t| now.saturating_duration_since(t) > window)
    {
        attempts.pop_front();
    }
    attempts.len()
}

fn prune<K: std::hash::Hash + Eq>(
    map: &mut HashMap<K, VecDeque<Instant>>,
    window: Duration,
    now: Instant,
) {
    if map.len() > 65_536 {
        map.retain(|_, a| recent(a, window, now) > 0);
    }
}

impl LoginLockout {
    pub fn new(disabled: bool) -> Self {
        Self {
            state: Mutex::default(),
            disabled,
        }
    }

    /// Process-wide state shared by the login and game listeners.
    pub fn global() -> Arc<Self> {
        static G: OnceLock<Arc<LoginLockout>> = OnceLock::new();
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

    /// The lock on this attempt, if any: the IP rule first, then the account rule, as
    /// in `LoginGameTx`. `account` is the account number or name as the client sent it.
    pub fn check(&self, ip: Option<IpAddr>, account: &str, now: Instant) -> Option<LoginLock> {
        if self.disabled {
            return None;
        }
        let mut st = self.lock();
        if let Some(ip) = ip.filter(|ip| !ip.is_loopback())
            && let Some(a) = st.by_ip.get_mut(&ip)
            && recent(a, IP_FAILURE_WINDOW, now) >= IP_FAILURE_LIMIT
        {
            return Some(LoginLock::IpBlocked);
        }
        if let Some(a) = st.by_account.get_mut(&account_key(account)?)
            && recent(a, ACCOUNT_FAILURE_WINDOW, now) >= ACCOUNT_FAILURE_LIMIT
        {
            return Some(LoginLock::AccountDisabled);
        }
        None
    }

    /// Record a refused attempt (`InsertLoginAttempt(.., Failed = true)`).
    pub fn note_failure(&self, ip: Option<IpAddr>, account: &str, now: Instant) {
        // Operator analytics sees every refused attempt, even with the limits disabled.
        crate::login_failure_log::report(ip, account);
        if self.disabled {
            return;
        }
        let mut st = self.lock();
        if let Some(ip) = ip.filter(|ip| !ip.is_loopback()) {
            st.by_ip.entry(ip).or_default().push_back(now);
            prune(&mut st.by_ip, IP_FAILURE_WINDOW, now);
        }
        if let Some(key) = account_key(account) {
            st.by_account.entry(key).or_default().push_back(now);
            prune(&mut st.by_account, ACCOUNT_FAILURE_WINDOW, now);
        }
    }
}

/// Map key for an account as typed: trimmed, case folded. `None` for no account
/// (`LoginGameTx` answers an empty account before it counts anything).
fn account_key(account: &str) -> Option<String> {
    let key = account.trim().to_ascii_lowercase();
    (!key.is_empty() && key != "0").then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> Option<IpAddr> {
        Some(IpAddr::from([203, 0, 113, n]))
    }

    #[test]
    fn the_tenth_failure_disables_the_account_for_five_minutes() {
        let g = LoginLockout::new(false);
        let t0 = Instant::now();
        for i in 0..ACCOUNT_FAILURE_LIMIT as u8 {
            assert_eq!(g.check(ip(i), "123456", t0), None, "attempt {i}");
            // A different address each time: the lock follows the account.
            g.note_failure(ip(i), "123456", t0);
        }
        assert_eq!(
            g.check(ip(200), "123456", t0),
            Some(LoginLock::AccountDisabled)
        );
        assert_eq!(
            g.check(ip(200), "654321", t0),
            None,
            "other accounts are free"
        );
        let later = t0 + ACCOUNT_FAILURE_WINDOW + Duration::from_secs(1);
        assert_eq!(g.check(ip(200), "123456", later), None);
    }

    #[test]
    fn attempts_while_disabled_keep_the_account_disabled() {
        let g = LoginLockout::new(false);
        let t0 = Instant::now();
        for _ in 0..ACCOUNT_FAILURE_LIMIT {
            g.note_failure(None, "acc", t0);
        }
        let t1 = t0 + Duration::from_secs(200);
        for _ in 0..ACCOUNT_FAILURE_LIMIT {
            g.note_failure(None, "acc", t1);
        }
        // The first ten have aged out; the ten made meanwhile have not.
        let t2 = t0 + ACCOUNT_FAILURE_WINDOW + Duration::from_secs(1);
        assert_eq!(g.check(None, "ACC ", t2), Some(LoginLock::AccountDisabled));
    }

    #[test]
    fn twenty_failures_block_the_ip_for_thirty_minutes_whatever_the_account() {
        let g = LoginLockout::new(false);
        let t0 = Instant::now();
        for i in 0..IP_FAILURE_LIMIT {
            assert_eq!(g.check(ip(1), &format!("acc{i}"), t0), None);
            g.note_failure(ip(1), &format!("acc{i}"), t0);
        }
        assert_eq!(g.check(ip(1), "fresh", t0), Some(LoginLock::IpBlocked));
        assert_eq!(g.check(ip(2), "fresh", t0), None);
        let later = t0 + IP_FAILURE_WINDOW + Duration::from_secs(1);
        assert_eq!(g.check(ip(1), "fresh", later), None);
    }

    #[test]
    fn loopback_is_exempt_from_the_ip_rule_only() {
        let g = LoginLockout::new(false);
        let lo: Option<IpAddr> = Some("127.0.0.1".parse().unwrap());
        let t0 = Instant::now();
        for i in 0..IP_FAILURE_LIMIT * 2 {
            g.note_failure(lo, &format!("acc{}", i % 4), t0);
        }
        assert_eq!(g.check(lo, "fresh", t0), None);
        assert_eq!(g.check(lo, "acc1", t0), Some(LoginLock::AccountDisabled));
    }

    #[test]
    fn an_empty_account_is_never_counted() {
        let g = LoginLockout::new(false);
        let t0 = Instant::now();
        for _ in 0..50 {
            g.note_failure(None, "0", t0);
            g.note_failure(None, "", t0);
        }
        assert_eq!(g.check(None, "0", t0), None);
        assert_eq!(g.check(None, "", t0), None);
    }
}
