//! 7.72 `MultiUse` rules for the digging, fishing and picking tools (`moveuse.dat`
//! "Digging", "Fishing" and "Picking" blocks), run natively before any Lua action.
//!
//! `UseObjects` (`moveuse.cc:2234`) hands the event to `HandleEvent` (`moveuse.cc:1494`):
//! rules are tried in file order, conditions short-circuit left to right (so `Random` and
//! `TestSkill` only draw once the type checks pass), and the first rule whose conditions
//! all hold runs its actions in order. A tool use that matches no rule here falls through
//! to the data pack's Lua actions.
//!
//! The two `IsPosition` pick rules (Fibula and Ankrahmun walls, with `Damage`) are not in
//! the table; those spots still go to Lua.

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

const PICK: u16 = 3456;
const SHOVEL: u16 = 3457;
const FISHING_ROD: u16 = 3483;
const WORM: u16 = 3492;
const FISH: u16 = 3578;
const SCARAB_COIN: u16 = 3042;
/// `Monster(Obj2,83)`: 7.72 race 83.
const SCARAB_RACE: &str = "Scarab";
/// 7.72 `SKILL_FISHING` (`enums.hh:568`) as Rust numbers it.
const FISHING: SkillNr = SkillNr::Fishing;

#[derive(Clone, Copy)]
enum Cond {
    /// `Random (n)`: `random(1, 100) <= n` (`moveuse.cc:349`).
    Random(i32),
    /// `!IsProtectionZone (User)` (`moveuse.cc:305`).
    UserNotInPz,
    /// `IsObjectInInventory (User,3492,0)` (`moveuse.cc:294`): a worm. Always holds in 7.4,
    /// which fished without worms (`MechanicsProfile::fishing_needs_worms`).
    UserHasWorm,
    /// `TestSkill (User,Fishing,diff,prob)`: `Probe(diff, prob, true)` (`moveuse.cc:222`).
    TestFishing(i32, i32),
}

#[derive(Clone, Copy)]
enum Act {
    /// `Change(Obj2,t,0)` (`moveuse.cc:1037`).
    ChangeTarget(u16),
    /// `Effect(Obj2,e)` (`moveuse.cc:993`).
    EffectTarget(u8),
    /// `MoveTopRel(Obj2,[0,0,1])` (`moveuse.cc:1314`).
    DropTopDown,
    /// `Monster(Obj2,83)` (`moveuse.cc:976`).
    ScarabAtTarget,
    /// `Create(Obj2,t,0)` (`moveuse.cc:960`).
    CreateAtTarget(u16),
    /// `Create(Obj1,t,0)`.
    CreateAtTool(u16),
    /// `DeleteInInventory(User,3492,0)` (`moveuse.cc:1408`): the worm. Nothing in 7.4.
    DeleteWorm,
}

struct Rule {
    tool: u16,
    target: u16,
    conds: &'static [Cond],
    acts: &'static [Act],
}

const fn rule(tool: u16, target: u16, conds: &'static [Cond], acts: &'static [Act]) -> Rule {
    Rule {
        tool,
        target,
        conds,
        acts,
    }
}

const EFFECT_DIG: u8 = 3;
const EFFECT_SPLASH: u8 = 2;
const EFFECT_ENERGY: u8 = 11;
const DIG: &[Act] = &[Act::EffectTarget(EFFECT_DIG)];
const SPLASH: &[Act] = &[Act::EffectTarget(EFFECT_SPLASH)];
const FISH_CONDS: &[Cond] = &[
    Cond::UserNotInPz,
    Cond::UserHasWorm,
    Cond::TestFishing(80, 50),
];

macro_rules! catch {
    ($water:expr, $fished:expr) => {
        rule(
            FISHING_ROD,
            $water,
            FISH_CONDS,
            &[
                Act::EffectTarget(EFFECT_SPLASH),
                Act::CreateAtTool(FISH),
                Act::ChangeTarget($fished),
                Act::DeleteWorm,
            ],
        )
    };
}

/// `moveuse.dat` lines 487-530, in file order.
const RULES: &[Rule] = &[
    // "Digging"
    rule(SHOVEL, 231, &[], DIG),
    rule(
        SHOVEL,
        593,
        &[],
        &[Act::ChangeTarget(594), Act::DropTopDown],
    ),
    rule(
        SHOVEL,
        606,
        &[],
        &[Act::ChangeTarget(607), Act::DropTopDown],
    ),
    rule(
        SHOVEL,
        608,
        &[],
        &[Act::ChangeTarget(609), Act::DropTopDown],
    ),
    rule(
        SHOVEL,
        614,
        &[Cond::Random(20)],
        &[
            Act::ChangeTarget(615),
            Act::EffectTarget(EFFECT_DIG),
            Act::DropTopDown,
        ],
    ),
    rule(SHOVEL, 614, &[], DIG),
    rule(
        SHOVEL,
        616,
        &[Cond::Random(95)],
        &[
            Act::ChangeTarget(617),
            Act::EffectTarget(EFFECT_DIG),
            Act::ScarabAtTarget,
        ],
    ),
    rule(
        SHOVEL,
        616,
        &[],
        &[
            Act::EffectTarget(EFFECT_DIG),
            Act::CreateAtTarget(SCARAB_COIN),
            Act::ChangeTarget(617),
        ],
    ),
    rule(SHOVEL, 617, &[], DIG),
    // "Fishing"
    catch!(4597, 4609),
    catch!(4598, 4610),
    catch!(4599, 4611),
    catch!(4600, 4612),
    catch!(4601, 4613),
    catch!(4602, 4614),
    rule(FISHING_ROD, 4597, &[], SPLASH),
    rule(FISHING_ROD, 4598, &[], SPLASH),
    rule(FISHING_ROD, 4599, &[], SPLASH),
    rule(FISHING_ROD, 4600, &[], SPLASH),
    rule(FISHING_ROD, 4601, &[], SPLASH),
    rule(FISHING_ROD, 4602, &[], SPLASH),
    rule(FISHING_ROD, 4609, &[], SPLASH),
    rule(FISHING_ROD, 4610, &[], SPLASH),
    rule(FISHING_ROD, 4611, &[], SPLASH),
    rule(FISHING_ROD, 4612, &[], SPLASH),
    rule(FISHING_ROD, 4613, &[], SPLASH),
    rule(FISHING_ROD, 4614, &[], SPLASH),
    rule(FISHING_ROD, 4615, &[], SPLASH),
    rule(FISHING_ROD, 4616, &[], SPLASH),
    rule(FISHING_ROD, 4617, &[], SPLASH),
    rule(FISHING_ROD, 4618, &[], SPLASH),
    rule(FISHING_ROD, 4619, &[], SPLASH),
    rule(FISHING_ROD, 4620, &[], SPLASH),
    rule(FISHING_ROD, 622, &[], SPLASH),
    // "Picking"
    rule(PICK, 372, &[], &[Act::ChangeTarget(394)]),
];

/// Whether `tool` has 7.72 rules here at all.
pub(crate) fn is_rule_tool(tool: u16) -> bool {
    matches!(tool, PICK | SHOVEL | FISHING_ROD)
}

impl GameWorld {
    /// Run the first 7.72 rule that matches `tool` used on map object `target`.
    /// `true` when one ran (the use is done), `false` to fall through to Lua.
    pub(crate) fn tool_multiuse_772(
        &mut self,
        user: CreatureId,
        tool: ItemId,
        target: Option<ItemId>,
    ) -> bool {
        let Some(tool_type) = self.items.get(tool).map(|i| i.item_type) else {
            return false;
        };
        if !is_rule_tool(tool_type.get()) {
            return false;
        }
        let Some(target) = target else {
            return false;
        };
        let Some(target_type) = self.items.get(target).map(|i| i.item_type) else {
            return false;
        };
        for rule in RULES {
            if rule.tool != tool_type.get() || rule.target != target_type.get() {
                continue;
            }
            if rule.conds.iter().all(|c| self.multiuse_condition(user, *c)) {
                for act in rule.acts {
                    self.multiuse_action(user, tool, target, *act);
                }
                return true;
            }
        }
        false
    }

    fn multiuse_condition(&mut self, user: CreatureId, cond: Cond) -> bool {
        match cond {
            Cond::Random(n) => self.parity_random(1, 100) <= n,
            Cond::UserNotInPz => {
                let pos = self.creatures.get(user).map(|k| k.position());
                !pos.and_then(|p| self.map.get_tile(p))
                    .is_some_and(|t| t.body().zone == ZoneType::Protection)
            }
            Cond::UserHasWorm => {
                !self.mechanics.profile.fishing_needs_worms
                    || !self
                        .collect_items_of_type(user, ItemTypeId(WORM), -1, false)
                        .is_empty()
            }
            Cond::TestFishing(diff, prob) => self.multiuse_probe_fishing(user, diff, prob),
        }
    }

    /// `TSkillProbe::Probe(Diff, Prob, true)` (`crskill.cc:546`): `Increase(1)` first,
    /// which sends the skills when the progress changed, then the probe draws.
    fn multiuse_probe_fishing(&mut self, user: CreatureId, diff: i32, prob: i32) -> bool {
        let profile = self.mechanics.profile;
        let tries = profile.combat_skill_tries(self.config.rate_skill().unwrap_or(1.0));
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

    fn multiuse_action(&mut self, user: CreatureId, tool: ItemId, target: ItemId, act: Act) {
        let target_pos = self.script_item_position(target);
        match act {
            Act::ChangeTarget(new_type) => {
                // `ChangeObject` (`moveuse.cc:401`) also starts the new type's expiry.
                let id = target.data().as_ffi();
                if self
                    .lua_script_item_transform(id, ItemTypeId(new_type), -1)
                    .is_ok()
                {
                    self.start_decay(target);
                }
            }
            Act::EffectTarget(effect) => {
                if let Some(pos) = target_pos {
                    self.broadcast_magic_effect(pos, effect);
                }
            }
            Act::DropTopDown => {
                if let Some(pos) = target_pos {
                    let below = Position::new(pos.x, pos.y, pos.z.saturating_add(1));
                    let _ = self.tile_relocate_to(pos, below);
                }
            }
            Act::ScarabAtTarget => {
                // `CreateMonster(Race, x, y, z, 0, 0, true)` (`crnonpl.cc:3190`): the
                // `EFFECT_ENERGY` goes where the monster landed.
                if let Some(pos) = target_pos
                    && let Ok(Some(id)) = self.lua_script_create_monster(
                        SCARAB_RACE,
                        pos.x,
                        pos.y,
                        pos.z,
                        false,
                        false,
                        0,
                    )
                    && let Some(placed) = self
                        .resolve_creature_u64(id)
                        .and_then(|c| self.creatures.get(c))
                        .map(|k| k.position())
                {
                    self.broadcast_magic_effect(placed, EFFECT_ENERGY);
                }
            }
            Act::CreateAtTarget(item_type) => {
                if let Some(pos) = target_pos {
                    self.lua_script_game_create_item(
                        ItemTypeId(item_type),
                        1,
                        Some((pos.x, pos.y, pos.z)),
                    )
                    .log_refused();
                }
            }
            Act::CreateAtTool(item_type) => {
                self.multiuse_create_at_tool(user, tool, ItemTypeId(item_type));
            }
            Act::DeleteWorm => {
                if self.mechanics.profile.fishing_needs_worms {
                    let _ = self.delete_at_creature(user, ItemTypeId(WORM), 1, -1);
                }
            }
        }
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
        let mut world = beat_driven_test_world();
        world.mechanics.profile = MechanicsProfile::for_version(version);
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        world.items_db = std::sync::Arc::new(load_items_db_for(&data).expect("items"));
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
        world
            .create_at_creature(user, ItemTypeId(FISHING_ROD), 1)
            .expect("rod");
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
        let rod = world.collect_items_of_type(user, ItemTypeId(FISHING_ROD), -1, false)[0].item_id;
        let water = world.items.insert(Item::new_single(WATER));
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
