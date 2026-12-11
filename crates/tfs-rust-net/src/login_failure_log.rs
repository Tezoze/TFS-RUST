//! Hands every refused login to the operator analytics writer.
//!
//! The login and game listeners run on the I/O pool, so this is a non-blocking push onto
//! a bounded queue: a full queue or no listener drops the row. Nothing here decides
//! anything; the lockout rules live in [`crate::login_lockout`].
//!
//! 772 reference: the query manager stored each failed attempt
//! (`tibia-querymanager` `query.cc` `InsertLoginAttempt`).

use std::net::IpAddr;
use std::sync::OnceLock;

use tokio::sync::mpsc;

use tfs_rust_db::analytics::LoginFailureRow;

/// Rows the queue holds before new ones are dropped.
pub const QUEUE_CAPACITY: usize = 8_192;

static SINK: OnceLock<mpsc::Sender<LoginFailureRow>> = OnceLock::new();

/// Start recording: returns the receiving end for the writer. `None` when recording was
/// already started (the first receiver stays the only one).
pub fn start() -> Option<mpsc::Receiver<LoginFailureRow>> {
    let (tx, rx) = mpsc::channel(QUEUE_CAPACITY);
    SINK.set(tx).is_ok().then_some(rx)
}

/// IPv4 packed like `players.lastip` (first octet in the low byte); 0 for anything else.
pub fn pack_ip(ip: Option<IpAddr>) -> u32 {
    match ip {
        Some(IpAddr::V4(v4)) => u32::from_le_bytes(v4.octets()),
        Some(IpAddr::V6(v6)) => v6
            .to_ipv4_mapped()
            .map_or(0, |v4| u32::from_le_bytes(v4.octets())),
        None => 0,
    }
}

/// The row for one refused attempt. `account` is what the client sent.
pub fn failure_row(ip: Option<IpAddr>, account: &str, unix_time: i64) -> LoginFailureRow {
    LoginFailureRow {
        time: unix_time,
        ip: pack_ip(ip),
        account_number: account.trim().parse().unwrap_or(0),
    }
}

/// Record one refused attempt. Never waits.
pub fn report(ip: Option<IpAddr>, account: &str) {
    let Some(tx) = SINK.get() else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let _ = tx.try_send(failure_row(ip, account, now));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_is_packed_like_lastip_and_other_peers_are_zero() {
        assert_eq!(pack_ip(Some(IpAddr::from([127, 0, 0, 1]))), 0x0100_007f);
        assert_eq!(pack_ip(None), 0);
        let mapped: IpAddr = "::ffff:10.1.2.3".parse().unwrap();
        assert_eq!(pack_ip(Some(mapped)), u32::from_le_bytes([10, 1, 2, 3]));
        let v6: IpAddr = "2001:db8::1".parse().unwrap();
        assert_eq!(pack_ip(Some(v6)), 0);
    }

    #[test]
    fn the_row_keeps_an_account_number_and_zero_for_a_name() {
        let ip = Some(IpAddr::from([203, 0, 113, 9]));
        assert_eq!(failure_row(ip, " 123456 ", 50).account_number, 123_456);
        assert_eq!(failure_row(ip, "bubble", 50).account_number, 0);
        assert_eq!(failure_row(ip, "123456", 50).time, 50);
    }
}
