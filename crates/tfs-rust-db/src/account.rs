//! Login / gameworld account checks — `IOLoginData::loginserverAuthentication` / `gameworldAuthentication`.
// C++ reference: `src/iologindata.cpp`.

use sqlx::Row;
use tfs_rust_common::error::{Result, TfsRustError};

use crate::password::{PasswordHashConfig, hash_bcrypt_async, verify_password};
use crate::pool::DbPool;

async fn load_character_names(pool: &DbPool, account_id: i32) -> Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT name FROM players WHERE account_id = ? AND deletion = 0 ORDER BY name ASC",
    )
    .bind(account_id)
    .fetch_all(pool.inner())
    .await
    .map_err(|e| TfsRustError::Database(e.to_string()))?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let name: String = r
            .try_get("name")
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        out.push(name);
    }
    Ok(out)
}

/// Load account by `name` (1098 / TFS 1.4.2), verify password, upgrade legacy SHA1 to bcrypt.
async fn authenticate_account_password(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_name: &str,
    password: &str,
) -> Result<Option<i32>> {
    let row = sqlx::query("SELECT id, password FROM accounts WHERE name = ?")
        .bind(account_name)
        .fetch_optional(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    verify_loaded_account(pool, hash_cfg, row, password).await
}

/// Load account by numeric `id` (7.72 account number), verify password, upgrade legacy SHA1.
//
// C++ reference: `gameserver/src/iologindata.cpp` `IOLoginData::loginserverAuthentication` /
// `gameworldAuthentication` — both `SELECT ... FROM accounts WHERE id = {accountNumber}`. The 7.72
// "account number" is the `accounts.id` primary key, not a separate column.
async fn authenticate_account_password_by_number(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_number: u32,
    password: &str,
) -> Result<Option<i32>> {
    let account_number = i32::try_from(account_number).map_err(|_| {
        TfsRustError::Database(format!("account number out of range: {account_number}"))
    })?;
    let row = sqlx::query("SELECT id, password FROM accounts WHERE id = ?")
        .bind(account_number)
        .fetch_optional(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    verify_loaded_account(pool, hash_cfg, row, password).await
}

/// Shared tail of the name/number auth paths: verify password against the loaded row and
/// optionally re-hash legacy SHA1 stores to bcrypt (`upgradeSha1OnLogin`).
async fn verify_loaded_account(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    row: Option<sqlx::mysql::MySqlRow>,
    password: &str,
) -> Result<Option<i32>> {
    let Some(row) = row else {
        return Ok(None);
    };
    let account_id: i32 = row
        .try_get("id")
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    let stored: String = row
        .try_get("password")
        .map_err(|e| TfsRustError::Database(e.to_string()))?;

    if !verify_password(password, &stored, *hash_cfg).await? {
        return Ok(None);
    }

    if hash_cfg.should_upgrade_sha1(&stored) {
        let upgraded = hash_bcrypt_async(password, hash_cfg.bcrypt_cost).await?;
        sqlx::query("UPDATE accounts SET password = ? WHERE id = ?")
            .bind(&upgraded)
            .bind(account_id)
            .execute(pool.inner())
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
    }

    Ok(Some(account_id))
}

/// Load premium expiry + character names for an authenticated account id.
async fn load_account_premium(pool: &DbPool, account_id: i32) -> Result<i64> {
    let row = sqlx::query("SELECT premium_ends_at FROM accounts WHERE id = ?")
        .bind(account_id)
        .fetch_optional(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(row
        .map(|r| {
            r.try_get::<Option<u32>, _>("premium_ends_at")
                .map_err(|e| TfsRustError::Database(e.to_string()))
                .map(|v| v.map(i64::from).unwrap_or(0))
        })
        .transpose()?
        .unwrap_or(0))
}

/// C++ `IOLoginData::updatePremiumTime` — `iologindata.cpp`.
pub async fn update_premium_ends_at(pool: &DbPool, account_id: i32, ends_at: u32) -> Result<()> {
    sqlx::query("UPDATE `accounts` SET `premium_ends_at` = ? WHERE `id` = ?")
        .bind(ends_at)
        .bind(account_id)
        .execute(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(())
}

/// C++ `IOLoginData::setAccountType` — `iologindata.cpp` (`luaPlayerSetAccountType`).
pub async fn update_account_type(pool: &DbPool, account_id: i32, account_type: u8) -> Result<()> {
    sqlx::query("UPDATE `accounts` SET `type` = ? WHERE `id` = ?")
        .bind(account_type)
        .bind(account_id)
        .execute(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(())
}

/// Build the login-server result tuple `(account_id, characters, premium_ends_at)` for an
/// already-authenticated account id. Shared between the name- and number-keyed entry points.
async fn loginserver_result(pool: &DbPool, account_id: i32) -> Result<(u32, Vec<String>, i64)> {
    let premium_ends_at = load_account_premium(pool, account_id).await?;
    let chars = load_character_names(pool, account_id).await?;
    let id_u32 = u32::try_from(account_id)
        .map_err(|_| TfsRustError::Database(format!("account id out of range: {account_id}")))?;
    Ok((id_u32, chars, premium_ends_at))
}

/// Confirm a character belongs to an authenticated account; returns the account id as `u32`.
async fn gameworld_result(
    pool: &DbPool,
    account_id: i32,
    character_name: &str,
) -> Result<Option<u32>> {
    let pid: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM players WHERE name = ? AND account_id = ? AND deletion = 0 LIMIT 1",
    )
    .bind(character_name)
    .bind(account_id)
    .fetch_optional(pool.inner())
    .await
    .map_err(|e| TfsRustError::Database(e.to_string()))?;
    if pid.is_none() {
        return Ok(None);
    }
    u32::try_from(account_id)
        .map(Some)
        .map_err(|_| TfsRustError::Database(format!("account id out of range: {account_id}")))
}

/// Returns `None` if account missing or password wrong. `(account_id, characters, premium_ends_at)`.
///
/// 1098 / TFS 1.4.2 account-**name** login (`src/iologindata.cpp` `loginserverAuthentication`).
pub async fn loginserver_authentication(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_name: &str,
    password: &str,
) -> Result<Option<(u32, Vec<String>, i64)>> {
    let Some(account_id) =
        authenticate_account_password(pool, hash_cfg, account_name, password).await?
    else {
        return Ok(None);
    };
    Ok(Some(loginserver_result(pool, account_id).await?))
}

/// 7.72 account-**number** login.
//
// C++ reference: `gameserver/src/iologindata.cpp` `IOLoginData::loginserverAuthentication(uint32_t
// accountNumber, ...)` — `SELECT id, password, type, premium_ends_at FROM accounts WHERE id = ?`.
pub async fn loginserver_authentication_by_number(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_number: u32,
    password: &str,
) -> Result<Option<(u32, Vec<String>, i64)>> {
    let Some(account_id) =
        authenticate_account_password_by_number(pool, hash_cfg, account_number, password).await?
    else {
        return Ok(None);
    };
    Ok(Some(loginserver_result(pool, account_id).await?))
}

/// Validate account password + that character belongs to account. Returns account id or None.
///
/// 1098 / TFS 1.4.2 account-**name** game login (`src/iologindata.cpp` `gameworldAuthentication`).
pub async fn gameworld_authentication(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_name: &str,
    password: &str,
    character_name: &str,
) -> Result<Option<u32>> {
    let Some(account_id) =
        authenticate_account_password(pool, hash_cfg, account_name, password).await?
    else {
        return Ok(None);
    };
    gameworld_result(pool, account_id, character_name).await
}

/// 7.72 account-**number** game login.
//
// C++ reference: `gameserver/src/iologindata.cpp` `IOLoginData::gameworldAuthentication(uint32_t
// accountNumber, const std::string& password, std::string& characterName)` —
// `SELECT id, password FROM accounts WHERE id = ?` then character-ownership check.
pub async fn gameworld_authentication_by_number(
    pool: &DbPool,
    hash_cfg: &PasswordHashConfig,
    account_number: u32,
    password: &str,
    character_name: &str,
) -> Result<Option<u32>> {
    let Some(account_id) =
        authenticate_account_password_by_number(pool, hash_cfg, account_number, password).await?
    else {
        return Ok(None);
    };
    gameworld_result(pool, account_id, character_name).await
}

/// Why a login with correct credentials is still refused — 772 `PerformRegistration`
/// login codes 10, 11 and 12 (`communication.cc:775-794`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRefusal {
    /// Code 10: the account has a running banishment.
    AccountBanished,
    /// Code 11: the character is locked until it is renamed.
    NameLocked,
    /// Code 12: the peer's IP address is banished.
    IpBanished,
}

impl LoginRefusal {
    /// The text 772 sends with `LOGIN_MESSAGE_ERROR` (`communication.cc:777-793`).
    pub fn message(self) -> &'static str {
        match self {
            LoginRefusal::AccountBanished => "Your account is banished.",
            LoginRefusal::NameLocked => "Your character is banished because of his/her name.",
            LoginRefusal::IpBanished => "Your IP address is banished.",
        }
    }
}

/// True while a ban row still applies: `expires_at == 0` never expires, as in TFS
/// `IOBan::isAccountBanned` (`ban.cpp`). Expired rows are cleaned up at boot
/// (`startup_ops::expire_ops_rows`).
pub fn ban_active(expires_at: i64, now_unix: i64) -> bool {
    expires_at == 0 || expires_at > now_unix
}

/// Whether `account_id` has a running row in `account_bans`.
pub async fn account_banished(pool: &DbPool, account_id: u32, now_unix: i64) -> Result<bool> {
    let Ok(account_id) = i32::try_from(account_id) else {
        return Ok(false);
    };
    let expires: Option<i64> =
        sqlx::query_scalar("SELECT expires_at FROM account_bans WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(pool.inner())
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(expires.is_some_and(|e| ban_active(e, now_unix)))
}

/// Whether `ip` (packed as `players.lastip` / `Player:getIp()`) has a running row in
/// `ip_bans`. `0` (unknown peer) is never banned.
pub async fn ip_banished(pool: &DbPool, ip: u32, now_unix: i64) -> Result<bool> {
    if ip == 0 {
        return Ok(false);
    }
    let expires: Option<i64> = sqlx::query_scalar("SELECT expires_at FROM ip_bans WHERE ip = ?")
        .bind(ip)
        .fetch_optional(pool.inner())
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(expires.is_some_and(|e| ban_active(e, now_unix)))
}

/// Whether the character has a row in `player_namelocks`.
pub async fn character_name_locked(pool: &DbPool, character_name: &str) -> Result<bool> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM player_namelocks nl \
         INNER JOIN players p ON p.id = nl.player_id \
         WHERE p.name = ? AND p.deletion = 0 LIMIT 1",
    )
    .bind(character_name)
    .fetch_optional(pool.inner())
    .await
    .map_err(|e| TfsRustError::Database(e.to_string()))?;
    Ok(found.is_some())
}

/// The ban checks of a game login, in the order of the 772 login codes (10, 11, 12).
/// `None` lets the login through.
pub async fn game_login_refusal(
    pool: &DbPool,
    account_id: u32,
    character_name: &str,
    ip: u32,
    now_unix: i64,
) -> Result<Option<LoginRefusal>> {
    if account_banished(pool, account_id, now_unix).await? {
        return Ok(Some(LoginRefusal::AccountBanished));
    }
    if character_name_locked(pool, character_name).await? {
        return Ok(Some(LoginRefusal::NameLocked));
    }
    if ip_banished(pool, ip, now_unix).await? {
        return Ok(Some(LoginRefusal::IpBanished));
    }
    Ok(None)
}

/// The ban checks of a character-list login: account, then IP.
pub async fn account_login_refusal(
    pool: &DbPool,
    account_id: u32,
    ip: u32,
    now_unix: i64,
) -> Result<Option<LoginRefusal>> {
    if account_banished(pool, account_id, now_unix).await? {
        return Ok(Some(LoginRefusal::AccountBanished));
    }
    if ip_banished(pool, ip, now_unix).await? {
        return Ok(Some(LoginRefusal::IpBanished));
    }
    Ok(None)
}

#[cfg(test)]
mod ban_tests {
    use super::*;

    #[test]
    fn a_ban_runs_until_it_expires_and_zero_never_expires() {
        assert!(ban_active(0, 1_000), "expires_at 0 is permanent");
        assert!(ban_active(1_001, 1_000));
        assert!(!ban_active(1_000, 1_000), "expired at the stated second");
        assert!(!ban_active(999, 1_000));
    }

    #[test]
    fn refusal_texts_match_the_772_login_messages() {
        // `communication.cc:777-793`.
        assert_eq!(
            LoginRefusal::AccountBanished.message(),
            "Your account is banished."
        );
        assert_eq!(
            LoginRefusal::NameLocked.message(),
            "Your character is banished because of his/her name."
        );
        assert_eq!(
            LoginRefusal::IpBanished.message(),
            "Your IP address is banished."
        );
    }
}
