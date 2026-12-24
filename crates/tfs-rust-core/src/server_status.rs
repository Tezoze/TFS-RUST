//! What server lists see of this server (`tfs_rust_net::status`).

use std::sync::Arc;

use tfs_rust_common::ProtocolVersion;
use tfs_rust_common::error::Result;
use tfs_rust_common::saturate;
use tfs_rust_net::status::{StatusCounts, StatusInfo, StatusService};

use crate::config::{ConfigManager, get_i64_or};
use crate::game_world::GameWorld;

/// `8.60` for 860.
fn client_name(version: ProtocolVersion) -> String {
    let raw = version.raw();
    format!("{}.{:02}", raw / 100, raw % 100)
}

/// `names`: the server name, its address and the message of the day, as the login port sends
/// them.
pub(crate) fn service(
    config: &ConfigManager,
    world: &GameWorld,
    version: ProtocolVersion,
    login_port: u16,
    [server_name, ip, motd]: [&str; 3],
) -> Result<Arc<StatusService>> {
    Ok(Arc::new(StatusService::new(StatusInfo {
        server_name: server_name.into(),
        ip: ip.into(),
        login_port,
        client: client_name(version),
        motd: motd.into(),
        max_players: saturate(get_i64_or(config, "maxPlayers", 0)?),
        map_name: config.map_name()?,
        map_width: u32::from(world.map.width),
        map_height: u32::from(world.map.height),
        rate_exp: config.rate_experience()?,
        rate_skill: config.rate_skill()?,
        rate_loot: config.rate_loot()?,
        rate_magic: config.rate_magic()?,
        rate_spawn: config.rate_spawn()?,
    })))
}

impl GameWorld {
    /// Once a second.
    pub(crate) fn tick_server_status(&self) {
        let Some(status) = &self.server_status else {
            return;
        };
        let counts = self.script_creature_counts();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        status.set_counts(StatusCounts {
            players: count(counts.players),
            record: self.players_record,
            monsters: count(counts.monsters),
            npcs: count(counts.npcs),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::CreatureKind;
    use crate::test_support::{minimal_world, test_config, test_player};
    use tfs_rust_common::Position;

    #[test]
    fn a_player_who_comes_online_is_counted() {
        let mut world = minimal_world();
        let version = ProtocolVersion::V860;
        let names = ["Name", "127.0.0.1", "Hi"];
        let status = service(&test_config(), &world, version, 7171, names).expect("service");
        world.server_status = Some(Arc::clone(&status));
        world.players_record = 9;
        let player = test_player("A", Position::new(100, 100, 7));
        world.creatures.insert(CreatureKind::Player(player));
        world.tick_server_status();
        let own = std::net::Ipv4Addr::LOCALHOST.into();
        let xml = status.answer(own, std::time::Instant::now()).expect("xml");
        assert!(
            xml.contains("<players online=\"1\" max=\"0\" peak=\"9\"/>"),
            "{xml}"
        );
        assert!(xml.contains("client=\"8.60\"") && xml.contains("<monsters total=\"0\"/>"));
    }
}
