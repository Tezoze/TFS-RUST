//! 772 rule-violation reports (`CRuleViolation`) and client error files.
//!
//! Corpus: `CRuleViolation` / `CErrorFileEntry` — `receiving.cc`. Account bans stay on
//! the existing unjust-kill punishment hook; this module does not write a punishment
//! row. The gamemaster request queue is `rule_request_772`.

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// `CRuleViolation` (`receiving.cc:1532`). Logs the report; does not insert a ban.
    pub(crate) fn player_classic_rule_violation(
        &mut self,
        cid: CreatureId,
        name: &str,
        reason: u8,
        action: u8,
        comment: &str,
        statement_id: u32,
        ip_banishment: bool,
    ) {
        // `CheckBanishmentRight` and `IP_BANISHMENT` both map to pack group `access`.
        if !self.reporter_may_banish(cid) {
            self.rule_fail(cid, "You have no authorization for this action.");
            return;
        }
        if comment.is_empty() {
            self.rule_fail(cid, "Please provide a comment for this report.");
            return;
        }
        if action == 6 && statement_id == 0 {
            self.rule_fail(cid, "Please provide a statement for this rule violation.");
            return;
        }
        let Some(target) = self.find_player_by_name(name) else {
            self.rule_fail(cid, "A player with this name does not exist.");
            return;
        };
        let target_name = self
            .creatures
            .get(target)
            .map_or_else(|| name.to_string(), |k| k.base().name.clone());
        tracing::info!(
            ?cid,
            target = %target_name,
            reason,
            action,
            statement_id,
            ip_banishment,
            "rule violation report"
        );
    }

    /// Client `0xF2` (Ctrl+J): a name report (8.55), a statement or bot report (8.56).
    /// Reports go to customer support, which this server does not have, so they are
    /// logged. From 8.57 NPCs and creatures cannot be reported (TibiaWiki `Updates/8.57`,
    /// news 1324). The client waits ten minutes before the next report unless the server
    /// answers `0xF2` (`CLIENT_860_RECV.md`, 0x414d70 / 0x4a3cf0), so every report gets
    /// one. The answer texts are this server's: no 8.60 source has them.
    pub(crate) fn player_report_860(
        &mut self,
        cid: CreatureId,
        report: &tfs_rust_common::game_packet::RuleViolationPayload,
    ) {
        const NAME: u8 = 0;
        const STATEMENT: u8 = 1;
        const BOT: u8 = 2;
        let caps = self.codec.version().caps();
        let allowed = match report.report_type {
            NAME => caps.name_reports,
            STATEMENT | BOT => caps.statement_reports,
            _ => false,
        };
        if !allowed {
            return;
        }
        let name = report.target_name.as_str();
        let not_a_player = self.version_raw() >= 857 && self.name_is_npc_or_creature(name);
        if name.is_empty() || not_a_player {
            self.report_answer(cid, "A player with this name does not exist.");
            return;
        }
        let mut statement_text = String::new();
        if report.report_type == STATEMENT {
            let statement = report
                .statement_id
                .filter(|&id| self.statement_reportable(id))
                .and_then(|id| self.statement_heard_by(id, cid));
            let speaker_matches = statement.as_ref().is_some_and(|s| {
                self.find_player_by_name(name)
                    .and_then(|t| self.creatures.player(t))
                    .is_none_or(|t| t.guid.get() == s.character_id)
            });
            match statement {
                Some(s) if speaker_matches => statement_text = s.text,
                _ => {
                    self.report_answer(cid, "You cannot report this statement.");
                    return;
                }
            }
        }
        let reporter = self
            .creatures
            .get(cid)
            .map_or_default(|k| k.base().name.clone());
        tracing::info!(
            reporter = %reporter,
            target = %name,
            report_type = report.report_type,
            reason = report.report_reason,
            comment = %report.comment,
            translation = %report.translation,
            statement_id = report.statement_id,
            statement = %statement_text,
            "player report"
        );
        self.report_answer(cid, "Your report has been sent.");
    }

    fn version_raw(&self) -> u16 {
        self.codec.version().raw()
    }

    /// 8.57: the name of an NPC or a creature race, and no player of that name is online.
    fn name_is_npc_or_creature(&self, name: &str) -> bool {
        if self.find_player_by_name(name).is_some() {
            return false;
        }
        self.npcs_db
            .iter()
            .any(|n| n.name.eq_ignore_ascii_case(name))
            // An NPC in the world that has no declarative definition (a script NPC).
            || self.creatures.npc_ids().iter().any(|&id| {
                self.creatures
                    .get(id)
                    .is_some_and(|k| k.base().name.eq_ignore_ascii_case(name))
            })
            || self.monsters_db.monsters.contains_key(&name.to_lowercase())
    }

    fn report_answer(&mut self, cid: CreatureId, text: &str) {
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        // On 10.98 `0xF2` is the store's balance.
        if self.codec.version().raw() >= 1098 {
            self.send_player_status_message(cid, text);
            return;
        }
        let msg = tfs_rust_net::outgoing_extra::send_report_answer(text);
        self.enqueue_outgoing(conn, msg.into_bytes());
    }

    /// `CErrorFileEntry` (`receiving.cc:1627`) — log only.
    pub(crate) fn log_client_error_file(
        &self,
        cid: CreatureId,
        title: &str,
        date: &str,
        stack: &str,
        comment: &str,
    ) {
        if stack.is_empty() && comment.is_empty() {
            return;
        }
        let name = self
            .creatures
            .get(cid)
            .map_or_default(|k| k.base().name.clone());
        let pos = self.creatures.get(cid).map(|k| k.position());
        tracing::info!(
            player = %name,
            ?pos,
            title,
            date,
            stack,
            comment,
            "client-error"
        );
    }

    fn reporter_may_banish(&self, cid: CreatureId) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        self.groups
            .groups
            .get(&p.group_id)
            .is_some_and(|g| g.access)
    }

    fn find_player_by_name(&self, name: &str) -> Option<CreatureId> {
        self.player_by_name
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, id)| *id)
    }

    fn rule_fail(&mut self, cid: CreatureId, text: &str) {
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let msg = tfs_rust_net::outgoing_extra::send_text_message_simple(
            self.codec.failure_message_type(),
            text,
        );
        self.enqueue_outgoing(conn, msg.into_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{beat_driven_test_world, insert_spectator_player, test_player};
    use tfs_rust_common::game_packet::RuleViolationPayload;
    use tfs_rust_common::{ConnId, Position, ProtocolVersion};
    use tfs_rust_content::groups::{Group, GroupDatabase};

    fn gm_world() -> (GameWorld, CreatureId) {
        let mut world = beat_driven_test_world();
        let mut groups = GroupDatabase::default();
        groups.groups.insert(
            1,
            Group {
                id: 1,
                name: "god".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: Default::default(),
            },
        );
        world.groups = std::sync::Arc::new(groups);
        let pos = Position::new(100, 100, 7);
        let cid = insert_spectator_player(&mut world, ConnId(1), test_player("God", pos));
        world.player_by_name.insert("God".into(), cid);
        (world, cid)
    }

    fn report(kind: u8, name: &str, statement_id: Option<u32>) -> RuleViolationPayload {
        RuleViolationPayload {
            report_type: kind,
            report_reason: 1,
            target_name: name.into(),
            comment: "bad".into(),
            translation: String::new(),
            statement_id,
        }
    }

    fn answers(world: &GameWorld, conn: ConnId) -> Vec<String> {
        world.sessions.outgoing.get(&conn).map_or_default(|v| {
            v.iter()
                .filter(|p| p.first() == Some(&0xF2))
                .map(|p| String::from_utf8_lossy(&p[3..]).into_owned())
                .collect()
        })
    }

    fn report_world(version: ProtocolVersion) -> (GameWorld, CreatureId, CreatureId) {
        let mut world = beat_driven_test_world();
        world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
        let pos = Position::new(100, 100, 7);
        let mut a = test_player("Alice", pos);
        a.guid = tfs_rust_common::PlayerGuid::new(10);
        let mut b = test_player("Bob", pos);
        b.guid = tfs_rust_common::PlayerGuid::new(11);
        let a = insert_spectator_player(&mut world, ConnId(1), a);
        let b = insert_spectator_player(&mut world, ConnId(2), b);
        world.player_by_name.insert("Alice".into(), a);
        world.player_by_name.insert("Bob".into(), b);
        (world, a, b)
    }

    /// 8.55 name report and the `0xF2` answer; 8.57: creatures cannot be reported.
    #[test]
    fn name_reports_get_an_answer_and_creatures_cannot_be_reported() {
        let (mut world, a, _b) = report_world(ProtocolVersion::V860);
        world.player_report_860(a, &report(0, "Bob", None));
        assert_eq!(
            answers(&world, ConnId(1)),
            vec!["Your report has been sent."]
        );
        world.sessions.outgoing.clear();
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let (_, monsters) = crate::test_support::load_sim_content_dbs(&data, None).expect("dbs");
        assert!(monsters.monsters.contains_key("rat"));
        world.monsters_db = monsters;
        world.player_report_860(a, &report(2, "Rat", None));
        assert_eq!(
            answers(&world, ConnId(1)),
            vec!["A player with this name does not exist."]
        );
        // 8.0 has no player reports.
        let (mut world, a, _b) = report_world(ProtocolVersion::V800);
        world.player_report_860(a, &report(0, "Bob", None));
        assert!(answers(&world, ConnId(1)).is_empty());
    }

    /// 8.56 statement report: only a statement the reporter heard, from its speaker.
    #[test]
    fn statement_reports_need_a_heard_statement_of_the_target() {
        let (mut world, a, b) = report_world(ProtocolVersion::V860);
        // Bob says something; from 8.60 the default channel is reportable.
        let id = world.log_player_speech(b, 1, 0, "hi");
        assert!(world.statement_reportable(id));
        assert_eq!(world.log_listener(id, a), id);
        world.player_report_860(a, &report(1, "Bob", Some(id)));
        assert_eq!(
            answers(&world, ConnId(1)),
            vec!["Your report has been sent."]
        );
        world.sessions.outgoing.clear();
        // Wrong speaker, or a statement Alice did not hear.
        world.player_report_860(a, &report(1, "Alice", Some(id)));
        world.player_report_860(a, &report(1, "Bob", Some(id + 1)));
        assert_eq!(
            answers(&world, ConnId(1)),
            vec![
                "You cannot report this statement.",
                "You cannot report this statement."
            ]
        );
        // 8.0: statement ids stay for gamemasters only.
        let (mut world, a, b) = report_world(ProtocolVersion::V800);
        let id = world.log_player_speech(b, 1, 0, "hi");
        assert!(!world.statement_reportable(id));
        assert_eq!(world.log_listener(id, a), 0);
    }

    #[test]
    fn empty_comment_returns_corpus_text() {
        let (mut world, cid) = gm_world();
        world.player_classic_rule_violation(cid, "God", 0, 0, "", 0, false);
        let pkts = world.sessions.outgoing.get(&ConnId(1)).expect("packet");
        let needle = b"Please provide a comment for this report.";
        assert!(
            pkts.iter()
                .any(|p| p.windows(needle.len()).any(|w| w == needle)),
            "empty comment must use the corpus failure text"
        );
    }
}
