//! 772 spawn tile search — `SearchSpawnField` + monsterhome radius rules.
//!
//! C++ reference: `info.cc` `SearchSpawnField`, `crnonpl.cc` `LoadMonsterhomes` /
//! `ProcessMonsterhomes`. Login temple Create: `cract.cc` `SetOnMap` /
//! `operate.cc` `CheckMapPlace(0)`.

use tfs_rust_common::Position;
use tfs_rust_common::enums::ZoneType;

use super::spawn_ring_740::search_spawn_ring;
use crate::formulas::{SpawnNearPlayer, SpawnPlacement};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::tile::{MapStackEntry, Tile, flags as tilestate};
use crate::visibility::can_see_floor;

/// Per-tile probe for classic BFS spawn search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpawnTileProbe {
    pub login_possible: bool,
    /// C++ `LoginBad` — spawn works but tile has moveable blockers.
    pub login_clean: bool,
    pub expansion_ok: bool,
}

/// C++ `LoadMonsterhomes` / `ProcessMonsterhomes` signed search distance.
pub(crate) fn classic772_signed_search_distance(home_radius: i32, act_in_zone: usize) -> i32 {
    let mut max_radius = home_radius;
    if max_radius < 0 {
        max_radius = 1;
    }
    if max_radius > 10 {
        max_radius = 10;
    }
    if act_in_zone == 0 {
        max_radius.min(1)
    } else {
        -max_radius
    }
}

/// C++ `ProcessMonsterhomes` player proximity radius shrink (`crnonpl.cc:1427-1455`).
pub(crate) fn shrink_spawn_radius_near_players(
    world: &GameWorld,
    home: Position,
    home_radius: i32,
) -> i32 {
    let mut max_radius = home_radius;
    if max_radius < 0 {
        max_radius = 1;
    }
    if max_radius > 10 {
        max_radius = 10;
    }

    let search_x = max_radius + 9;
    let search_y = max_radius + 7;

    // Corpus `TFindCreatures(FIND_PLAYERS)` over sectors + `CanSeeFloor`
    // (`crnonpl.cc:1432-1446`); sector index instead of a world scan (audit M4).
    // 7.8: only a player on the spawn's own floor blocks it (tibia.com news 394, `Updates/7.8`).
    let same_floor_only = world.mechanics.profile.pvp_rules.spawn_block_same_floor;
    world.for_each_player_near(home, search_x as u16, search_y as u16, |p| {
        let pos = p.base.position;
        if !can_see_floor(pos.z, home.z) || (same_floor_only && pos.z != home.z) {
            return true;
        }
        let dx = (i32::from(pos.x) - i32::from(home.x)).abs();
        let dy = (i32::from(pos.y) - i32::from(home.y)).abs();
        let radius = (dx - 9).max(dy - 7);
        if radius < max_radius {
            max_radius = radius;
        }
        true
    });

    max_radius
}

fn offset_position(center: Position, dx: i32, dy: i32) -> Position {
    Position::new(
        (i32::from(center.x) + dx).max(0) as u16,
        (i32::from(center.y) + dy).max(0) as u16,
        center.z,
    )
}

/// C++ `SearchFreeField` / `SearchLoginField` east-first spiral (`info.cc:761`, `info.cc:868`).
pub(crate) fn spiral_free_field_positions(center: Position, distance: i32) -> Vec<Position> {
    let mut out = Vec::new();
    let base_x = i32::from(center.x);
    let base_y = i32::from(center.y);
    let z = center.z;

    let mut offset_x = 0i32;
    let mut offset_y = 0i32;
    let mut current_distance = 0i32;
    // EAST → NORTH → WEST → SOUTH (`enums.hh` direction order).
    let mut direction = 0u8;

    while current_distance <= distance {
        let field_x = base_x + offset_x;
        let field_y = base_y + offset_y;
        if field_x >= 0 && field_y >= 0 {
            out.push(Position::new(field_x as u16, field_y as u16, z));
        }

        match direction {
            1 => {
                offset_y -= 1;
                if offset_y <= -current_distance {
                    direction = 2;
                }
            }
            2 => {
                offset_x -= 1;
                if offset_x <= -current_distance {
                    direction = 3;
                }
            }
            3 => {
                offset_y += 1;
                if offset_y >= current_distance {
                    direction = 0;
                }
            }
            _ => {
                offset_x += 1;
                if offset_x > current_distance {
                    current_distance = offset_x;
                    direction = 1;
                }
            }
        }
    }

    out
}

/// C++ `SearchLoginField` (`info.cc:861`) — spiral login probe up to `distance`.
pub(crate) fn search_login_field(
    center: Position,
    distance: i32,
    mut login_possible: impl FnMut(Position) -> bool,
) -> Option<Position> {
    let distance = distance.max(0);
    spiral_free_field_positions(center, distance)
        .into_iter()
        .find(|&pos| login_possible(pos))
}

/// 7.72 `SearchSpawnField` (`info.c`).
///
/// `phases` is a reusable buffer (`WorldScratch::spawn_phases`); only its capacity carries
/// over between the ~23k searches of a boot.
pub(crate) fn search_spawn_field(
    phases: &mut Vec<i32>,
    distance: i32,
    center: Position,
    mut probe_at: impl FnMut(Position) -> SpawnTileProbe,
    mut tie_roll: impl FnMut() -> i32,
) -> Option<Position> {
    let minimize = distance >= 0;
    let distance = distance.unsigned_abs().min(30) as i32;
    // No radius-0 shortcut: the original still draws the `random(0, 99)` tie-break for the
    // centre tile, so a shortcut would skip one draw of the shared stream.

    let grid = (2 * distance + 1) as usize;
    let need = grid * grid;
    if phases.len() < need {
        phases.resize(need, i32::MAX);
    }
    phases[..need].fill(i32::MAX);
    let idx = |ox: i32, oy: i32| -> usize {
        let row = (oy + distance) as usize;
        let col = (ox + distance) as usize;
        row * grid + col
    };

    phases[idx(0, 0)] = 0;

    let mut best_pos: Option<Position> = None;
    let mut best_tie = -1i32;
    let mut expansion_phase = 0i32;

    loop {
        let mut found = false;
        let mut expanded = false;

        // 7.72 `SearchSpawnField` (`info.c`) scans x columns outermost
        // (`for dx ... for dy ...`); this fixes the order of the tie-break draws.
        for ox in -distance..=distance {
            for oy in -distance..=distance {
                if phases[idx(ox, oy)] != expansion_phase {
                    continue;
                }

                let pos = offset_position(center, ox, oy);
                let probe = probe_at(pos);

                if probe.expansion_ok || expansion_phase == 0 {
                    for nx in -1..=1 {
                        for ny in -1..=1 {
                            if nx == 0 && ny == 0 {
                                continue;
                            }
                            let nox = ox + nx;
                            let noy = oy + ny;
                            if nox < -distance
                                || nox > distance
                                || noy < -distance
                                || noy > distance
                            {
                                continue;
                            }
                            // The original overwrites any neighbour still above this
                            // phase, even one an orthogonal step already set lower:
                            // `if(Map(dx+ddx, dy+ddy) > Pass) Map(...) = Pass + |ddx| + |ddy|`.
                            let step = (nox - ox).abs() + (noy - oy).abs();
                            if phases[idx(nox, noy)] > expansion_phase {
                                phases[idx(nox, noy)] = expansion_phase + step;
                            }
                        }
                    }
                    expanded = true;
                }

                if probe.login_possible {
                    // C++ `SearchSpawnField` tie-break `random(0, 99)` (`info.cc`) — glibc parity
                    // stream, not `thread_rng` (Finding 19).
                    let tie = tie_roll() + if probe.login_clean { 100 } else { 0 };
                    if tie > best_tie {
                        best_tie = tie;
                        best_pos = Some(pos);
                    }
                    found = true;
                }
            }
        }

        if (found && minimize) || !expanded {
            break;
        }
        expansion_phase += 1;
    }

    best_pos
}

impl GameWorld {
    /// 772 `SearchFreeField` — `info.cc:761`. East-first spiral; `HouseID == 0` (no house tiles).
    ///
    /// Used by `CreateMonster` after `SearchSummonField` (`crnonpl.cc:3169`). Return value is
    /// ignored there on failure — callers should `unwrap_or(center)`.
    pub(crate) fn search_free_field(&self, center: Position, distance: i32) -> Option<Position> {
        let distance = distance.max(0);
        spiral_free_field_positions(center, distance)
            .into_iter()
            .find(|&pos| self.free_field_tile_ok(pos))
    }

    /// `SearchFreeField` tile probe — shared by `creature_lib` closest-free search.
    pub(crate) fn is_free_field_tile(&self, pos: Position) -> bool {
        self.free_field_tile_ok(pos)
    }

    /// `SearchFreeField` MovePossible arm (`info.cc:775–778`) + house gate with `HouseID == 0`.
    fn free_field_tile_ok(&self, pos: Position) -> bool {
        // `HouseID == 0` → reject all house tiles (`info.cc:782–783`).
        if matches!(self.map.get_tile(pos), Some(crate::tile::Tile::House(_))) {
            return false;
        }
        self.free_field_move_possible(pos)
    }

    /// `SearchFreeField` MovePossible arm alone (`info.cc:775–778`), no house gate.
    pub(crate) fn free_field_move_possible(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let chain = body.map_object_chain();
        let Some(crate::tile::MapStackEntry::Ground(server_id)) = chain.first() else {
            return false;
        };
        if !self.items_db.is_terrain_bank(*server_id) {
            return false;
        }
        // Creatures are UNPASS containers — occupied tiles fail.
        if !body.creatures().is_empty() {
            return false;
        }
        for entry in &chain {
            match entry {
                crate::tile::MapStackEntry::Ground(sid) => {
                    if self.items_db.is_unpassable_for_field(*sid) {
                        return false;
                    }
                    // AVOID allowed only with BED (`info.cc:777–778`).
                    if self.items_db.is_avoid(*sid) && (body.flags & tilestate::BED) == 0 {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return false;
                    };
                    let sid = item.item_type;
                    if self.items_db.is_unpassable_for_field(sid) {
                        return false;
                    }
                    if self.items_db.is_avoid(sid) && (body.flags & tilestate::BED) == 0 {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Creature(_) => return false,
            }
        }
        true
    }

    /// 772 `SearchSpawnField` per-tile probe (`info.cc:940–1009`).
    ///
    /// No TFS `forced` / `FLAG_IGNOREBLOCKITEM` short-circuit — that incorrectly allowed
    /// UNPASS+UNMOVE wall tiles on respawn (`forced = !startup`).
    pub(crate) fn probe_spawn_tile(
        &self,
        _cid: CreatureId,
        pos: Position,
        place_in_pz: bool,
        home_house_id: u32,
    ) -> SpawnTileProbe {
        let fail = SpawnTileProbe {
            login_possible: false,
            login_clean: false,
            expansion_ok: false,
        };
        let Some(tile) = self.map.get_tile(pos) else {
            return fail;
        };

        // House gate: `HouseID == 0` rejects all houses; else only matching house.
        if let Tile::House(h) = tile
            && (home_house_id == 0 || h.house_id != home_house_id)
        {
            return fail;
        }

        let body = tile.body();
        // `Obj == NONE` → skip (`info.cc:948–950`).
        let chain = body.map_object_chain();
        if chain.is_empty() {
            return fail;
        }

        // Monsterhomes always pass `Player=false` → skip every PZ tile (`info.cc:944–946`).
        // NPC temple spawns set `place_in_pz` when home is PZ (TFS-shaped temple NPCs).
        if place_in_pz {
            if body.zone != ZoneType::Protection {
                return fail;
            }
        } else if body.zone == ZoneType::Protection {
            return fail;
        }

        let mut expansion_ok = true;
        let mut login_possible = true;
        let mut login_bad = false;

        for entry in &chain {
            let server_id = match entry {
                MapStackEntry::Creature(_) => {
                    login_possible = false;
                    continue;
                }
                MapStackEntry::Ground(sid) => *sid,
                MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        login_possible = false;
                        continue;
                    };
                    item.item_type
                }
            };

            // UNPASS + UNMOVE → hard block; UNPASS alone → LoginBad (`info.cc:962–968`).
            // Field Unpass includes Bank+wp0 after cliff clear-solid (lesson 171/255).
            if self.items_db.is_unpassable_for_field(server_id) {
                if self.items_db.is_immovable(server_id) {
                    expansion_ok = false;
                    login_possible = false;
                } else {
                    login_bad = true;
                }
            }

            // AVOID + UNMOVE: ExpansionPossible=false; LoginPossible &= !Player.
            // Monster/NPC spawn uses Player=false → login flag unchanged (`info.cc:971–976`).
            // Any `AVOID` object: fields, but also stairs, trapdoors, holes and chairs.
            if self.items_db.is_avoid(server_id) {
                if self.items_db.is_immovable(server_id) {
                    expansion_ok = false;
                }
                login_bad = true;
            }
        }

        let login_clean = login_possible && !login_bad;
        SpawnTileProbe {
            login_possible,
            login_clean,
            expansion_ok,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_spawn_creature(
        &mut self,
        cid: CreatureId,
        slot_index: usize,
        center: Position,
        home_radius: i32,
        startup: bool,
        forced: bool,
        extended_pos: bool,
    ) -> bool {
        match self.mechanics.profile.spawn_placement {
            SpawnPlacement::TfsShuffle => {
                self.find_and_place_creature_tfs(cid, center, extended_pos, forced, home_radius)
            }
            SpawnPlacement::Classic772Bfs => {
                // `forced` is TFS `placeCreature` only — 772 `SearchSpawnField` has no force path.
                let _ = forced;
                let Some(slot) = self.spawns.slot(slot_index) else {
                    return false;
                };
                // A monster belongs to its home's area, an NPC to its own square
                // (`TCreature::SetOnMap`, `cract.c:245`).
                let home = if self.creatures.npc(cid).is_some() {
                    center
                } else {
                    self.spawns.zone_center(slot.zone_index).unwrap_or(center)
                };
                let act = slot
                    .home_index
                    .map_or(0, |hi| self.spawns.count_occupied_in_home(hi));
                let mut effective_radius = home_radius;
                if !startup
                    && self.mechanics.profile.spawn_near_player == SpawnNearPlayer::RadiusShrink
                {
                    effective_radius = shrink_spawn_radius_near_players(self, home, home_radius);
                    if effective_radius < 0 {
                        return false;
                    }
                }
                // An empty home searches with its own radius, not with the one a player nearby
                // made smaller (`ProcessMonsterhomes`: `min(1, MH.Radius)`).
                let search_radius = if act == 0 {
                    home_radius
                } else {
                    effective_radius
                };
                let signed_dist = classic772_signed_search_distance(search_radius, act);
                let home_tile = self.map.get_tile(home);
                let place_in_pz = home_tile.is_some_and(|t| t.body().zone == ZoneType::Protection);
                let home_house_id = match home_tile {
                    Some(Tile::House(h)) => h.house_id,
                    _ => 0,
                };
                let pos = if self.mechanics.profile.spawns_fill_a_ring {
                    search_spawn_ring(signed_dist.abs(), home, |try_pos| {
                        self.probe_spawn_tile(cid, try_pos, place_in_pz, home_house_id)
                    })
                } else {
                    let mut phases = std::mem::take(&mut self.scratch.spawn_phases);
                    let pos = search_spawn_field(
                        &mut phases,
                        signed_dist,
                        home,
                        |try_pos| self.probe_spawn_tile(cid, try_pos, place_in_pz, home_house_id),
                        || self.parity_random(0, 99),
                    );
                    self.scratch.spawn_phases = phases;
                    // `CreateMonster` looks again: a square with a box or a field on it was good
                    // enough above, and here the monster goes up to two squares aside. That may
                    // be outside its home, and then it leaves on its first turn.
                    pos.map(|at| self.search_free_field(at, 2).unwrap_or(at))
                };
                let Some(pos) = pos else {
                    return false;
                };
                if let Some(kind) = self.creatures.get_mut(cid) {
                    kind.set_position(pos);
                }
                self.map.register_creature_at(pos, cid);
                true
            }
        }
    }

    /// 772 `Create` onto a map container after `SetOnMap` temple fallback (`cract.cc:334-349`).
    ///
    /// `CheckMapPlace(0, …)` skips `IsMapBlocked` (`operate.cc:601-603`) so an occupied
    /// BANK tile is legal. Requires a loaded tile with ground (BANK); do **not** use
    /// `FLAG_NOLIMIT` — that would also accept void / UNPASS walls.
    pub(crate) fn commit_set_on_map_create(&mut self, cid: CreatureId, pos: Position) -> bool {
        let has_bank = self
            .map
            .get_tile(pos)
            .is_some_and(|t| t.body().ground.is_some());
        if !has_bank {
            return false;
        }
        if let Some(kind) = self.creatures.get(cid) {
            let old = kind.position();
            let on_old = self
                .map
                .get_tile(old)
                .is_some_and(|t| t.body().creatures().contains(&cid));
            if on_old && old != pos {
                self.map.unregister_creature_at(old, cid);
            }
        }
        let is_player = self.creatures.player(cid).is_some();
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.set_position(pos);
        }
        self.map.register_creature_role_at(pos, cid, is_player);
        true
    }
}

#[cfg(test)]
#[path = "spawn_placement_tests.rs"]
mod tests;
