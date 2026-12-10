//! Why a script-facing world operation was refused.

/// The reason behind a refused [`crate::ScriptHost`] call.
///
/// The common reasons are variants a native caller can match on. The text of each one is
/// what a Lua script sees as the error message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptError {
    #[error("creature not found")]
    CreatureNotFound,
    #[error("player not found")]
    PlayerNotFound,
    #[error("not a player")]
    NotAPlayer,
    #[error("npc not found")]
    NpcNotFound,
    #[error("not an npc")]
    NotAnNpc,
    #[error("item not found")]
    ItemNotFound,
    #[error("container not found")]
    ContainerNotFound,
    /// Any other reason, in words.
    #[error("{0}")]
    Other(String),
}

/// Result of a script-facing world operation.
pub type ScriptResult<T> = Result<T, ScriptError>;

impl From<String> for ScriptError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl From<&str> for ScriptError {
    fn from(message: &str) -> Self {
        Self::Other(message.to_owned())
    }
}

/// Lets a caller that still reports plain text use `?` on a [`ScriptResult`].
impl From<ScriptError> for String {
    fn from(error: ScriptError) -> Self {
        error.to_string()
    }
}
