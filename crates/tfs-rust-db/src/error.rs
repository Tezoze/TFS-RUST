//! Errors from the database layer.

use tfs_rust_common::error::TfsRustError;

/// A failed database call. The SQLx error is kept whole, so a caller can tell a deadlock
/// from a missing row without reading the message.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// The driver or the server refused the statement.
    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),
    /// A stored or supplied value does not fit what the schema or the game expects.
    #[error("database error: {0}")]
    Invalid(String),
    /// The connection settings are unusable.
    #[error("config error: {0}")]
    Config(String),
}

pub type Result<T> = std::result::Result<T, DbError>;

/// Callers outside this crate still speak [`TfsRustError`]; the text is unchanged.
impl From<DbError> for TfsRustError {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Sqlx(source) => Self::Database(source.to_string()),
            DbError::Invalid(message) => Self::Database(message),
            DbError::Config(message) => Self::Config(message),
        }
    }
}
