//! Chat channel registry and Lua loader.
//!
//! C++ reference: `src/chat.cpp` `Chat::load` — channel registration from XML (adapted to
//! self-registering Lua convention).

use std::path::Path;
use std::sync::Arc;

use crate::runtime::{LuaError, LuaRuntime, PendingChatChannel};

/// Chat channel definition loaded from Lua scripts.
///
/// C++ reference: `chat.h` `ChatChannel` — channel identity + hook storage.
/// Hooks are `Arc` so the game thread can keep them after the def is copied
/// into the plain channel list.
#[derive(Debug)]
pub struct ChatChannelDef {
    pub id: u16,
    pub name: String,
    pub public: bool,
    pub on_speak: Option<Arc<mlua::RegistryKey>>,
    pub can_join: Option<Arc<mlua::RegistryKey>>,
    pub on_join: Option<Arc<mlua::RegistryKey>>,
    pub on_leave: Option<Arc<mlua::RegistryKey>>,
}

impl From<PendingChatChannel> for ChatChannelDef {
    fn from(pending: PendingChatChannel) -> Self {
        Self {
            id: pending.id,
            name: pending.name,
            public: pending.public,
            on_speak: pending.on_speak.map(Arc::new),
            can_join: pending.can_join.map(Arc::new),
            on_join: pending.on_join.map(Arc::new),
            on_leave: pending.on_leave.map(Arc::new),
        }
    }
}

/// Load all chat channel scripts from `data/scripts/chatchannels/*.lua`.
///
/// No manifest file — every `.lua` directly under `data/scripts/chatchannels/` (and the same
/// folder of the version overlays) self-registers
/// via `Channel(id, name):register()`. This mirrors the `data/scripts/actions` and
/// `data/scripts/talkactions` convention.
///
/// C++ reference: `chat.cpp` `Chat::load` — channel registration (adapted from XML to
/// self-registering Lua).
pub fn load_chat_channel_scripts(
    runtime: &mut LuaRuntime,
    data_dir: &Path,
) -> Result<Vec<ChatChannelDef>, LuaError> {
    let dir = data_dir.join("scripts/chatchannels");
    if !dir.exists() {
        tracing::warn!("Chat channels directory not found: {}", dir.display());
        return Ok(Vec::new());
    }

    // `files_in` merges the version overlays (`data/versions/<v>/scripts/chatchannels`).
    for path in runtime.files_in(&dir, false) {
        if path.extension().is_some_and(|e| e == "lua") {
            let path_string = path.display().to_string();
            if let Err(e) = runtime.load_channel_script(&path_string) {
                tracing::warn!("Failed to load channel script {}: {e}", path.display());
            }
        }
    }

    // Convert pending channels to channel definitions
    let pending = runtime.drain_pending_chat_channels();
    let channels: Vec<ChatChannelDef> = pending.into_iter().map(Into::into).collect();

    tracing::info!("Loaded {} chat channels", channels.len());
    Ok(channels)
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    use std::path::PathBuf;
    use tfs_rust_common::{DataPaths, ProtocolVersion};

    fn channels(version: ProtocolVersion) -> Vec<ChatChannelDef> {
        let data_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .set_data_paths(DataPaths::for_version(&data_root, version))
            .expect("data paths");
        let mut defs = load_chat_channel_scripts(&mut runtime, &data_root).expect("channels");
        defs.sort_by_key(|c| c.id);
        defs
    }

    /// 8.60 adds Trade-Rookgaard (7.9) and Party (8.4); Trade is no longer open to all.
    #[test]
    fn version_860_channels_come_from_the_overlay() {
        let base = channels(ProtocolVersion::V772);
        let v860 = channels(ProtocolVersion::V860);
        let ids = |d: &[ChatChannelDef]| d.iter().map(|c| c.id).collect::<Vec<_>>();
        assert!(!ids(&base).contains(&8) && !ids(&base).contains(&9));
        let find = |id: u16| v860.iter().find(|c| c.id == id).expect("channel");
        assert_eq!(find(8).name, "Trade-Rookgaard");
        assert_eq!(find(9).name, "Party");
        assert!(find(8).can_join.is_some() && find(9).can_join.is_some());
        let trade = find(5);
        assert!(!trade.public && trade.can_join.is_some());
        let base_trade = base.iter().find(|c| c.id == 5).expect("trade");
        assert!(base_trade.public && base_trade.can_join.is_none());
    }

    /// 7.9 brought the Rookgaard trade channel and the trade channel rules; the Party
    /// channel is 8.1 (data/versions/860).
    #[test]
    fn version_800_channels_come_from_the_overlay() {
        let v800 = channels(ProtocolVersion::V800);
        let find = |id: u16| v800.iter().find(|c| c.id == id);
        let rook = find(8).expect("Trade-Rookgaard on 8.0");
        assert_eq!(rook.name, "Trade-Rookgaard");
        assert!(rook.can_join.is_some());
        let trade = find(5).expect("trade");
        assert!(!trade.public && trade.can_join.is_some());
        assert!(find(9).is_none(), "the Party channel is 8.1");
    }
}
