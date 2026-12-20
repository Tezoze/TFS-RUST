//! 8.0 quest log window: `0xF0` (log) and `0xF1` (quest line) requests.
//!
//! The 8.00 client added the window; 7.72 has none, so this only answers on the 8.0
//! codec. Quest data comes from `data/XML/quests.xml` (`tfs_rust_content::quests`).
//! C++ reference: `800src/game.cpp` `Game::playerShowQuestLog` / `playerShowQuestLine`,
//! `800src/protocolgame.cpp` `sendQuestLog` / `sendQuestLine`.

use tfs_rust_net::outgoing_extra::{send_quest_line, send_quest_log};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// The player's value for storage `key`, or `None` when the key is unset
    /// (`Player::getStorageValue` returning `false`).
    fn quest_storage(&self, cid: CreatureId, key: u32) -> Option<i32> {
        let p = self.creatures.player(cid)?;
        p.persist
            .as_ref()?
            .storage
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    }

    fn quest_log_enabled(&self) -> bool {
        self.codec.version().caps().quest_log
    }

    /// `Game::playerShowQuestLog`.
    pub(crate) fn player_show_quest_log(&mut self, cid: CreatureId) {
        if !self.quest_log_enabled() {
            return;
        }
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let entries = self.quests.quest_log(|k| self.quest_storage(cid, k));
        let rows: Vec<(u16, &str, bool)> = entries
            .iter()
            .map(|e| (e.id, e.name.as_str(), e.completed))
            .collect();
        let msg = send_quest_log(&rows);
        self.enqueue_outgoing(conn, msg.into_bytes());
    }

    /// `Game::playerShowQuestLine`: an unknown quest id is ignored.
    pub(crate) fn player_show_quest_line(&mut self, cid: CreatureId, quest_id: u16) {
        if !self.quest_log_enabled() {
            return;
        }
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let Some(missions) = self
            .quests
            .quest_line(quest_id, |k| self.quest_storage(cid, k))
        else {
            return;
        };
        let rows: Vec<(&str, &str)> = missions
            .iter()
            .map(|m| (m.name.as_str(), m.description.as_str()))
            .collect();
        let msg = send_quest_line(quest_id, &rows);
        self.enqueue_outgoing(conn, msg.into_bytes());
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::{ConnId, Position, ProtocolVersion};

    use crate::test_world::support::{
        beat_driven_test_world, insert_spectator_player, test_player,
    };

    const XML: &str = r#"
        <quests>
            <quest name="Q" startstorageid="1001" startstoragevalue="1">
                <mission name="M" storageid="1001" startvalue="1" endvalue="2">
                    <missionstate id="1" description="go" />
                </mission>
            </quest>
        </quests>
    "#;

    #[test]
    fn quest_log_answers_from_790() {
        for (version, expect) in [
            (ProtocolVersion::V772, false),
            (ProtocolVersion::V800, true),
            (ProtocolVersion::V860, true),
        ] {
            let mut world = beat_driven_test_world();
            world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
            world.quests = tfs_rust_content::quests::QuestCatalog::parse(XML).expect("xml");
            let conn = ConnId(1);
            let cid = insert_spectator_player(
                &mut world,
                conn,
                test_player("Q", Position::new(100, 100, 7)),
            );
            world.player_set_storage(cid, 1001, 1).expect("storage");
            world.player_show_quest_log(cid);
            world.player_show_quest_line(cid, 1);
            let pkts = world
                .sessions
                .outgoing
                .get(&conn)
                .cloned()
                .unwrap_or_default();
            let log = pkts.iter().find(|b| b.first() == Some(&0xF0));
            let line = pkts.iter().find(|b| b.first() == Some(&0xF1));
            assert_eq!(log.is_some(), expect, "{version}");
            assert_eq!(line.is_some(), expect, "{version}");
            if expect {
                assert_eq!(log.unwrap()[..], [0xF0, 1, 0, 1, 0, 1, 0, b'Q', 0]);
                assert_eq!(
                    line.unwrap()[..],
                    [0xF1, 1, 0, 1, 1, 0, b'M', 2, 0, b'g', b'o']
                );
            }
        }
    }
}
