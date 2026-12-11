//! Protocol known-creature table + reverse conn index for `AnnounceChangedCreature`.
//!
//! Corpus: `FirstKnowingConnection` then `IsVisible` — `operate.cc` `AnnounceChangedCreature`.
//! Forward map is `sessions.known_creatures`; reverse is `sessions.conns_by_known_wire`.

use std::collections::HashSet;

use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_common::protocol_constants::{MAX_CLIENT_VIEWPORT_X, MAX_CLIENT_VIEWPORT_Y};
use tfs_rust_net::creature_known::KnownCreatureTable;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::creature_wire_id;
use crate::tile::{client_creature_stack_pos, client_creature_stack_pos_cip};

/// Widest X and Y distance at which `protocol_can_see` accepts a body: the viewport half
/// (8 and 6), its extra far column and row, and the floor offset of up to 7 on the surface.
const VISIBLE_BODY_RANGE_X: u16 = (MAX_CLIENT_VIEWPORT_X + 1 + 7) as u16;
const VISIBLE_BODY_RANGE_Y: u16 = (MAX_CLIENT_VIEWPORT_Y + 1 + 7) as u16;

impl GameWorld {
    /// Drop reverse index entries for `conn` (call before removing the forward table).
    pub(crate) fn unindex_known_conn(&mut self, conn: ConnId) {
        if let Some(table) = self.sessions.known_creatures.get(&conn) {
            for wire in table.iter() {
                if let Some(conns) = self.sessions.conns_by_known_wire.get_mut(&wire) {
                    conns.remove(&conn);
                    if conns.is_empty() {
                        self.sessions.conns_by_known_wire.remove(&wire);
                    }
                }
            }
        }
    }

    pub(crate) fn index_known_conn(&mut self, conn: ConnId, known: &KnownCreatureTable) {
        for wire in known.iter() {
            self.sessions
                .conns_by_known_wire
                .entry(wire)
                .or_default()
                .insert(conn);
        }
    }

    /// Take the known table for a map/move encode. Reverse index is cleared until
    /// [`Self::commit_known_creatures_after_send`].
    pub(crate) fn take_known_creatures_for_send(&mut self, conn: ConnId) -> KnownCreatureTable {
        self.unindex_known_conn(conn);
        self.sessions
            .known_creatures
            .remove(&conn)
            .unwrap_or_default()
    }

    /// Drop known + fully-sent + reverse index for a disconnect / takeover.
    pub(crate) fn forget_known_creatures_for_conn(&mut self, conn: ConnId) {
        self.unindex_known_conn(conn);
        self.sessions.known_creatures.remove(&conn);
        self.sessions.fully_sent.remove(&conn);
        self.sessions.on_client.remove(&conn);
    }

    pub(crate) fn creature_is_on_client(&self, conn: ConnId, wire_id: u32) -> bool {
        self.sessions
            .on_client
            .get(&conn)
            .is_some_and(|s| s.contains(&wire_id))
    }

    pub(crate) fn note_creature_on_client(&mut self, conn: ConnId, wire_id: u32) {
        self.sessions
            .on_client
            .entry(conn)
            .or_default()
            .insert(wire_id);
    }

    pub(crate) fn forget_creature_on_client(&mut self, conn: ConnId, wire_id: u32) {
        if let Some(set) = self.sessions.on_client.get_mut(&conn) {
            set.remove(&wire_id);
        }
    }

    /// Map shift drops a column without `0x6C`. Those ids must leave the drawn set
    /// or the next step is a `0x6D` onto empty pavement.
    pub(crate) fn forget_client_creatures_outside_view(
        &mut self,
        conn: ConnId,
        viewer: CreatureId,
    ) {
        let Some(set) = self.sessions.on_client.get(&conn).cloned() else {
            return;
        };
        let drop: Vec<u32> = set
            .into_iter()
            .filter(|wire| !self.client_still_shows(viewer, *wire))
            .collect();
        for wire in drop {
            self.forget_creature_on_client(conn, wire);
        }
    }

    /// Full `0x64` replaces the client map. Keep only bodies that description drew.
    pub(crate) fn replace_client_bodies_with_viewport(&mut self, conn: ConnId, viewer: CreatureId) {
        self.sessions.on_client.insert(conn, Default::default());
        self.note_client_bodies_where(conn, viewer, |_| true);
    }

    /// After an adjacent viewer step: drop the discarded strip, then mark the new one.
    pub(crate) fn sync_client_bodies_after_viewer_step(
        &mut self,
        conn: ConnId,
        viewer: CreatureId,
        old_pos: Position,
        new_pos: Position,
        replaced_map: bool,
    ) {
        if replaced_map {
            self.replace_client_bodies_with_viewport(conn, viewer);
            return;
        }
        self.forget_client_creatures_outside_view(conn, viewer);
        let px = i32::from(new_pos.x);
        let py = i32::from(new_pos.y);
        let pz = i32::from(new_pos.z);
        let min_x = px - MAX_CLIENT_VIEWPORT_X;
        let min_y = py - MAX_CLIENT_VIEWPORT_Y;
        let width = MAX_CLIENT_VIEWPORT_X * 2 + 2;
        let height = MAX_CLIENT_VIEWPORT_Y * 2 + 2;
        if old_pos.y > new_pos.y {
            self.note_client_bodies_in_rect(conn, viewer, min_x, min_y, width, 1, pz);
        } else if old_pos.y < new_pos.y {
            self.note_client_bodies_in_rect(conn, viewer, min_x, min_y + height - 1, width, 1, pz);
        }
        if old_pos.x < new_pos.x {
            self.note_client_bodies_in_rect(conn, viewer, min_x + width - 1, min_y, 1, height, pz);
        } else if old_pos.x > new_pos.x {
            self.note_client_bodies_in_rect(conn, viewer, min_x, min_y, 1, height, pz);
        }
    }

    fn client_still_shows(&self, viewer: CreatureId, wire_id: u32) -> bool {
        let Some(cid) = self.creature_by_wire_id(wire_id) else {
            return false;
        };
        if !self.viewer_has_creature_on_client(viewer, cid) {
            return false;
        }
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return false;
        };
        self.can_see_position(viewer, pos)
            && (0..10).contains(&self.client_stack_index(viewer, pos, cid))
    }

    fn note_client_bodies_where(
        &mut self,
        conn: ConnId,
        viewer: CreatureId,
        include: impl Fn(Position) -> bool,
    ) {
        let Some(viewer_pos) = self.creatures.get(viewer).map(|k| k.position()) else {
            return;
        };
        // Only bodies near the viewer can pass `can_see_position`, so ask the sector index
        // for those instead of walking every creature in the world on each player step.
        let mut nearby = std::mem::take(&mut self.scratch.creature_ids);
        nearby.clear();
        self.map.grid.collect_spectators(
            viewer_pos.x,
            viewer_pos.y,
            viewer_pos.z,
            VISIBLE_BODY_RANGE_X,
            VISIBLE_BODY_RANGE_Y,
            &mut nearby,
        );
        let wires: Vec<u32> = nearby
            .iter()
            .filter_map(|&cid| {
                let kind = self.creatures.get(cid)?;
                let (wire, pos) = (creature_wire_id(cid, kind), kind.position());
                if !include(pos) || !self.can_see_position(viewer, pos) {
                    return None;
                }
                if !self.viewer_has_creature_on_client(viewer, cid) {
                    return None;
                }
                if !(0..10).contains(&self.client_stack_index(viewer, pos, cid)) {
                    return None;
                }
                Some(wire)
            })
            .collect();
        nearby.clear();
        self.scratch.creature_ids = nearby;
        for wire in wires {
            self.note_creature_on_client(conn, wire);
        }
    }

    fn note_client_bodies_in_rect(
        &mut self,
        conn: ConnId,
        viewer: CreatureId,
        x0: i32,
        y0: i32,
        width: i32,
        height: i32,
        z: i32,
    ) {
        self.note_client_bodies_where(conn, viewer, |pos| {
            let x = i32::from(pos.x);
            let y = i32::from(pos.y);
            i32::from(pos.z) == z && (x0..x0 + width).contains(&x) && (y0..y0 + height).contains(&y)
        });
    }

    fn client_stack_index(&self, viewer: CreatureId, pos: Position, cid: CreatureId) -> i32 {
        let Some(tile) = self.map.get_tile(pos) else {
            return -1;
        };
        let body = tile.body();
        if self.uses_cip_map_order(viewer) {
            let bottoms = body
                .down_items()
                .iter()
                .filter(|id| self.item_is_cip_priority_bottom(**id))
                .count();
            client_creature_stack_pos_cip(body, cid, bottoms)
        } else {
            client_creature_stack_pos(body, cid)
        }
    }

    /// Knowers of `wire_id` who `canSee` `pos`, plus the creature's own conn.
    /// C++ `AnnounceChangedCreature` / `FirstKnowingConnection` — `operate.cc`.
    pub(crate) fn knower_conns_who_can_see(
        &self,
        cid: CreatureId,
        pos: Position,
        wire_id: u32,
    ) -> Vec<ConnId> {
        let mut out: Vec<ConnId> = Vec::new();
        let mut seen: HashSet<ConnId> = HashSet::new();
        if let Some(&own) = self.sessions.creature_to_conn.get(&cid) {
            out.push(own);
            seen.insert(own);
        }
        if let Some(conns) = self.sessions.conns_by_known_wire.get(&wire_id) {
            for &conn in conns {
                if !seen.insert(conn) {
                    continue;
                }
                let Some(&viewer) = self.sessions.conn_to_creature.get(&conn) else {
                    continue;
                };
                if self.can_see_position(viewer, pos)
                    && self.is_creature_fully_sent_to_conn(conn, wire_id)
                {
                    out.push(conn);
                }
            }
        }
        out
    }

    pub(crate) fn broadcast_to_knowers(
        &mut self,
        cid: CreatureId,
        pos: Position,
        wire_id: u32,
        packet: Vec<u8>,
    ) {
        // `AnnounceChangedCreature` skips connections not in game state (`operate.cc:72`),
        // so a player whose connection `Die()`d hears no more changes, his own included.
        let conns = self.knower_conns_who_can_see(cid, pos, wire_id);
        for conn in conns {
            if self.sessions.dead.contains(&conn) {
                continue;
            }
            self.enqueue_outgoing(conn, packet.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tfs_rust_common::{ConnId, Position};

    use crate::login_out::creature_wire_id;
    use crate::test_world::support;

    /// The sector lookup must mark exactly the bodies a walk over every creature marks:
    /// near and far, at the viewport edges, on other floors and far outside the screen.
    #[test]
    fn drawn_bodies_match_a_walk_over_every_creature() {
        for viewer_z in [7u8, 8] {
            let mut world = support::minimal_world();
            let viewer_pos = Position::new(200, 200, viewer_z);
            support::ensure_walkable_tile(
                &mut world.map,
                viewer_pos,
                support::TEST_SYNTHETIC_GROUND_WP,
            );
            let conn = ConnId(7);
            let viewer = support::insert_spectator_player(
                &mut world,
                conn,
                support::test_player("Viewer", viewer_pos),
            );
            let mut n = 0;
            for z in viewer_z.saturating_sub(7)..=viewer_z + 3 {
                for dx in [
                    -40i32, -18, -17, -16, -10, -9, -8, 0, 1, 8, 9, 10, 16, 17, 18, 40,
                ] {
                    for dy in [
                        -40i32, -16, -15, -14, -8, -7, -6, 0, 1, 6, 7, 8, 14, 15, 16, 40,
                    ] {
                        if dx == 0 && dy == 0 && z == viewer_z {
                            continue;
                        }
                        let pos = Position::new((200 + dx) as u16, (200 + dy) as u16, z);
                        support::ensure_walkable_tile(
                            &mut world.map,
                            pos,
                            support::TEST_SYNTHETIC_GROUND_WP,
                        );
                        n += 1;
                        support::insert_monster(&mut world, &format!("Rat{n}"), pos, 200);
                    }
                }
            }

            let expected: BTreeSet<u32> = world
                .creatures
                .iter()
                .filter(|(cid, kind)| {
                    let pos = kind.position();
                    world.can_see_position(viewer, pos)
                        && world.viewer_has_creature_on_client(viewer, *cid)
                        && (0..10).contains(&world.client_stack_index(viewer, pos, *cid))
                })
                .map(|(cid, kind)| creature_wire_id(cid, kind))
                .collect();
            assert!(expected.len() > 50, "the fixture puts bodies on screen");

            world.replace_client_bodies_with_viewport(conn, viewer);
            let got: BTreeSet<u32> = world.sessions.on_client[&conn].iter().copied().collect();
            assert_eq!(got, expected, "viewer floor {viewer_z}");
        }
    }
}
