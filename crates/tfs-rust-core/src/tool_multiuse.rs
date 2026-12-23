//! 7.72 `MultiUse` rules of the shovel, the pick and the fishing rod (`moveuse.dat` "Digging",
//! "Picking" and "Fishing" blocks).
//!
//! The shipped tool scripts call them first (`onUseShovel`, `onUsePick`, `onUseFishingRod`), then
//! the data pack's own cases (`tool_use.rs`). They also run for a tool without a script. The item
//! ids and the chances are in `data/defs/tools.lua`.
//!
//! `UseObjects` (`moveuse.cc:2234`) hands the event to `HandleEvent` (`moveuse.cc:1494`):
//! rules are tried in file order, conditions short-circuit left to right (so `Random` and
//! `TestSkill` only draw once the type checks pass), and the first rule whose conditions
//! all hold runs its actions in order.
//!
//! The two `IsPosition` pick rules (Fibula and Ankrahmun walls, with `Damage`) are not here;
//! those spots go to Lua.

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::combat::SkillNr;
use crate::refused::LogRefused;
use slotmap::Key;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::ZoneType;

const PICK: ItemTypeId = ItemTypeId(3456);
const SHOVEL: ItemTypeId = ItemTypeId(3457);
const FISHING_ROD: ItemTypeId = ItemTypeId(3483);
/// Sand with nothing in it, sand over a hole, scarab sand and that sand once dug.
const SAND: u16 = 231;
const SAND_OVER_HOLE: u16 = 614;
const SAND_HOLE: u16 = 615;
const SCARAB_SAND: u16 = 616;
const DUG_SCARAB_SAND: u16 = 617;
/// 7.72 `SKILL_FISHING` (`enums.hh:568`) as Rust numbers it.
const FISHING: SkillNr = SkillNr::Fishing;

const EFFECT_DIG: u8 = 3;
const EFFECT_SPLASH: u8 = 2;
const EFFECT_ENERGY: u8 = 11;

impl GameWorld {
    /// Run the 7.72 rule for `tool` used on map object `target`, if there is one.
    /// `true` when one ran (the use is done).
    pub(crate) fn tool_multiuse_772(
        &mut self,
        user: CreatureId,
        tool: ItemId,
        target: Option<ItemId>,
    ) -> bool {
        match self.items.get(tool).map(|i| i.item_type) {
            Some(PICK) => self.pick_rule_772(target),
            Some(SHOVEL) => self.shovel_rule_772(target),
            Some(FISHING_ROD) => self.fishing_rule_772(user, tool, target),
            _ => false,
        }
    }

    /// The target of a rule: item, type and field.
    fn multiuse_target(&self, target: Option<ItemId>) -> Option<(ItemId, u16, Position)> {
        let target = target?;
        let item_type = self.items.get(target)?.item_type;
        Some((target, item_type.get(), self.script_item_position(target)?))
    }

    /// "Picking": a hidden hole.
    pub(crate) fn pick_rule_772(&mut self, target: Option<ItemId>) -> bool {
        let Some((target, target_type, _)) = self.multiuse_target(target) else {
            return false;
        };
        let hole = self.tool_ids.named_ids.get("pickHoleOpen").copied();
        match hole.filter(|_| self.tool_ids.pick_hole_grounds.contains(&target_type)) {
            Some(hole) => {
                self.multiuse_change(target, hole);
                true
            }
            None => false,
        }
    }

    /// "Digging".
    pub(crate) fn shovel_rule_772(&mut self, target: Option<ItemId>) -> bool {
        let Some((target, target_type, pos)) = self.multiuse_target(target) else {
            return false;
        };
        let below = Position::new(pos.x, pos.y, pos.z.saturating_add(1));
        match target_type {
            hole if self.tool_ids.holes.contains(&hole) => {
                self.multiuse_change(target, hole + 1);
                let _ = self.tile_relocate_to(pos, below);
            }
            SAND | DUG_SCARAB_SAND => self.broadcast_magic_effect(pos, EFFECT_DIG),
            SAND_OVER_HOLE => {
                let opens = self.random_percent(self.tool_ids.sand_hole_chance);
                if opens {
                    self.multiuse_change(target, SAND_HOLE);
                }
                self.broadcast_magic_effect(pos, EFFECT_DIG);
                if opens {
                    let _ = self.tile_relocate_to(pos, below);
                }
            }
            SCARAB_SAND if self.random_percent(self.tool_ids.scarab_spawn_chance) => {
                self.multiuse_change(target, DUG_SCARAB_SAND);
                self.broadcast_magic_effect(pos, EFFECT_DIG);
                self.dig_up_scarab(pos);
            }
            SCARAB_SAND => {
                self.broadcast_magic_effect(pos, EFFECT_DIG);
                if let Some(&coin) = self.tool_ids.named_ids.get("scarabCoin") {
                    self.lua_script_game_create_item(
                        ItemTypeId(coin),
                        1,
                        Some((pos.x, pos.y, pos.z)),
                    )
                    .log_refused();
                }
                self.multiuse_change(target, DUG_SCARAB_SAND);
            }
            _ => return false,
        }
        true
    }

    /// "Fishing": out of a protection zone and with a worm, the skill is tried
    /// (`TestSkill`). The splash shows whatever happens.
    pub(crate) fn fishing_rule_772(
        &mut self,
        user: CreatureId,
        rod: ItemId,
        target: Option<ItemId>,
    ) -> bool {
        let Some((target, target_type, pos)) = self.multiuse_target(target) else {
            return false;
        };
        let fishing = &self.tool_ids.fishing;
        let fished_out = fishing.water.get(&target_type).copied();
        if fished_out.is_none() && !fishing.empty_water.contains(&target_type) {
            return false;
        }
        let (diff, chance) = (fishing.skill_roll, fishing.chance);
        let (worm, fish) = (fishing.worm.map(ItemTypeId), ItemTypeId(fishing.fish));
        let user_pos = self.creatures.get(user).map(|k| k.position());
        let in_pz = user_pos
            .and_then(|p| self.map.get_tile(p))
            .is_some_and(|t| t.body().zone == ZoneType::Protection);
        let caught = fished_out.filter(|_| {
            !in_pz
                && worm.is_none_or(|worm| {
                    !self.collect_items_of_type(user, worm, -1, false).is_empty()
                })
                && self.multiuse_probe_fishing(user, diff, chance)
        });
        self.broadcast_magic_effect(pos, EFFECT_SPLASH);
        // A script of `onGainSkillTries` may have taken the water or the rod away.
        let still_there = self.items.contains_key(rod) && self.items.contains_key(target);
        if let Some(fished_out) = caught.filter(|_| still_there) {
            self.multiuse_create_at_tool(user, rod, fish);
            self.multiuse_change(target, fished_out);
            if let Some(worm) = worm {
                let _ = self.delete_at_creature(user, worm, 1, -1);
            }
        }
        true
    }

    /// `Random (n)`: `random(1, 100) <= n` (`moveuse.cc:349`).
    fn random_percent(&self, chance: u32) -> bool {
        self.parity_random(1, 100) <= i32::try_from(chance).unwrap_or(i32::MAX)
    }

    /// `ChangeObject` (`moveuse.cc:401`) also starts the new type's expiry.
    fn multiuse_change(&mut self, target: ItemId, new_type: u16) {
        let id = target.data().as_ffi();
        if self
            .lua_script_item_transform(id, ItemTypeId(new_type), -1)
            .is_ok()
        {
            self.start_decay(target);
        }
    }

    /// `CreateMonster(Race, x, y, z, 0, 0, true)` (`crnonpl.cc:3190`): the `EFFECT_ENERGY` goes
    /// where the monster landed.
    fn dig_up_scarab(&mut self, pos: Position) {
        let name = self.tool_ids.scarab_monster.clone();
        if let Ok(Some(id)) =
            self.lua_script_create_monster(&name, pos.x, pos.y, pos.z, false, false, 0)
            && let Some(placed) = self
                .resolve_creature_u64(id)
                .and_then(|c| self.creatures.get(c))
                .map(|k| k.position())
        {
            self.broadcast_magic_effect(placed, EFFECT_ENERGY);
        }
    }

    /// `TSkillProbe::Probe(Diff, Prob, true)` (`crskill.cc:546`): `Increase(1)` first,
    /// which sends the skills when the progress changed, then the probe draws.
    fn multiuse_probe_fishing(&mut self, user: CreatureId, diff: i32, prob: i32) -> bool {
        let profile = self.mechanics.profile;
        let tries = self.natural_skill_tries(user, FISHING);
        let hooks = &self.mechanics.hooks;
        let (gained, act) = match self.creatures.get_mut(user) {
            Some(CreatureKind::Player(p)) => {
                let gained = p.skill_increase(FISHING, tries, &profile, hooks);
                (gained, FISHING.level(&p.skills))
            }
            _ => return false,
        };
        self.notify_skill_tries_gained(user, FISHING, gained);
        crate::combat::math::probe_hit(act, diff, prob, &self.parity_rng)
    }

    /// `CreateObject(Obj1.getContainer(), ...)` (`moveuse.cc:374`): a body slot means
    /// `CreateAtCreature`, a container `Create` into it (the map once if it is full),
    /// the map a `Create` on that tile.
    fn multiuse_create_at_tool(&mut self, user: CreatureId, tool: ItemId, item_type: ItemTypeId) {
        match self.resolve_item_parent_cylinder(tool) {
            Some(Cylinder::Inventory { .. }) => {
                let _ = self.create_at_creature(user, item_type, 1);
            }
            Some(Cylinder::Container { item_id, .. }) => {
                let added = self
                    .add_item_to_container(item_id, item_type, 1, -1, 0)
                    .ok()
                    .flatten();
                if added.is_none()
                    && let Some(pos) = self.script_item_position(tool)
                {
                    self.lua_script_game_create_item(item_type, 1, Some((pos.x, pos.y, pos.z)))
                        .log_refused();
                }
            }
            Some(Cylinder::Tile { pos }) => {
                self.lua_script_game_create_item(item_type, 1, Some((pos.x, pos.y, pos.z)))
                    .log_refused();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::CylinderFlags;
    use crate::formulas::MechanicsProfile;
    use crate::item::Item;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        load_items_db_for, test_player,
    };
    use tfs_rust_common::{MechanicsVersion, ProtocolVersion};

    /// Casts the rod until a fish bites, at most `casts` times. Returns the fishing tries, the
    /// fish and the worms the player ends up with.
    fn fish(version: MechanicsVersion, worms: u16, casts: u32) -> (u64, u32, u32) {
        const WATER: u16 = 4597;
        const WORM: u16 = 3492;
        const FISH: u16 = 3578;
        let mut world = beat_driven_test_world();
        world.mechanics.profile = MechanicsProfile::for_version(version);
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        world.items_db = std::sync::Arc::new(load_items_db_for(&data).expect("items"));
        let paths = tfs_rust_common::DataPaths::for_version(&data, version);
        world.tool_ids = crate::tool_use::load_in(&paths);
        world.seed_parity_rng(1);
        let pos = Position::new(100, 100, 7);
        let water_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, water_pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("Fisher", pos);
        // Not so many tries that the level moves.
        player.skills.fishing = 80;
        player.capacity = 100_000;
        let user = insert_player(&mut world, player);
        world
            .create_at_creature(user, ItemTypeId(2853), 1)
            .expect("bag");
        world.create_at_creature(user, FISHING_ROD, 1).expect("rod");
        if worms > 0 {
            world
                .create_at_creature(user, ItemTypeId(WORM), worms)
                .expect("worms");
        }
        let held = |world: &GameWorld, t: u16| -> u32 {
            world
                .collect_items_of_type(user, ItemTypeId(t), -1, false)
                .iter()
                .filter_map(|r| world.items.get(r.item_id))
                .map(|i| u32::from(i.count))
                .sum()
        };
        let rod = world.collect_items_of_type(user, FISHING_ROD, -1, false)[0].item_id;
        let water = world.items.insert(Item::new_single(WATER));
        let water = world
            .internal_add_item_to_tile(water_pos, water, CylinderFlags::NO_LIMIT)
            .expect("water");
        for _ in 0..casts {
            assert!(world.tool_multiuse_772(user, rod, Some(water)));
            if held(&world, FISH) > 0 {
                break;
            }
        }
        let tries = world
            .creatures
            .player(user)
            .expect("player")
            .skills
            .fishing_tries;
        (tries, held(&world, FISH), held(&world, WORM))
    }

    #[test]
    fn fishing_needs_a_worm_from_7_5() {
        for version in [
            ProtocolVersion::V772,
            ProtocolVersion::V800,
            ProtocolVersion::V860,
            ProtocolVersion::V1098,
        ] {
            let version = MechanicsVersion::from(version);
            assert_eq!(fish(version, 0, 20), (0, 0, 0), "{version}: no worm");
            let (tries, fish, worms) = fish(version, 5, 20);
            assert!(tries > 0, "{version}");
            assert_eq!((fish, worms), (1, 4), "{version}: the worm is used up");
        }
    }

    /// docs/740.md: 7.4 fished without worms, and does not use up any a player carries.
    #[test]
    fn fishing_740_needs_no_worm() {
        let (tries, caught, _) = fish(MechanicsVersion::V740, 0, 20);
        assert!(tries > 0);
        assert_eq!(caught, 1);
        let (_, caught, worms) = fish(MechanicsVersion::V740, 5, 20);
        assert_eq!((caught, worms), (1, 5));
    }
}
