//! Native spawn loot then Lua `onSpawn` mutate hook (data-pack Lua Phase 4).
//!
//! Ordering: allow-gate → place → roll loot (non-summons, non-empty) → combat
//! recompute when loot rolled → `on_monster_spawned` → combat recompute again
//! only if a mutate callback is registered (equipment may have changed).
//!
//! Pack: `Monster:onSpawn` / `EventCallback(EVENT_CALLBACK_ONSPAWN)`.
//! Corpus: `TMonster::TMonster` spawn inventory (`crnonpl.cc:2050`).

use tfs_rust_content::monsters::LootBlock;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::lua_scope::fire_on_monster_spawned;

impl GameWorld {
    /// Finish a placed monster: roll spawn loot (unless summoned), then Lua mutate.
    pub(crate) fn finish_monster_spawn(
        &mut self,
        cid: CreatureId,
        loot: &[LootBlock],
        startup: bool,
        artificial: bool,
    ) {
        let is_summon = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().master.is_some());
        let rolled_loot = !is_summon && !loot.is_empty();
        if rolled_loot {
            self.roll_monster_spawn_loot(cid, loot);
            self.recompute_monster_combat_from_equipment(cid);
        }
        // 772 `TMonster::TMonster` ends with `Combat.CheckCombatValues()` (`crnonpl.cc:2108`).
        // A fresh `TCombat` has `Fist = false` (`crcombat.cc:25`) and `GetWeapon` always sets a
        // weapon or `Fist = true`, so the weapon check sees a change and calls
        // `DelayAttack(2000)` (`crcombat.cc:146`): no monster swings in its first 2 seconds.
        let server_ms = self.server_ms;
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, 2000);
        }
        // `Create` of the creature container ends with `NotifyAllCreatures(OBJECT_CREATED)`:
        // a sleeping NPC in range wakes for any creature (`crnonpl.cc:1863-1867`).
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.npc_dispatch_creature_move(cid, pos, pos, false);
        }
        fire_on_monster_spawned(self, cid, startup, artificial);
        if self.events.has_monster_spawned_callback()
            && matches!(self.creatures.get(cid), Some(CreatureKind::Monster(_)))
        {
            self.recompute_monster_combat_from_equipment(cid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_dispatcher::EventDispatcher;
    use crate::test_support::{insert_monster, minimal_world};
    use std::cell::Cell;
    use std::rc::Rc;
    use tfs_rust_common::Position;
    use tfs_rust_content::monsters::{
        MonsterDefenses, MonsterOutfit, MonsterType, MonsterTypeFlags,
    };

    struct HookRc(Rc<Cell<u32>>);

    impl EventDispatcher for HookRc {
        fn on_monster_spawned(
            &self,
            _creature: CreatureId,
            _pos: Position,
            _startup: bool,
            _artificial: bool,
        ) {
            self.0.set(self.0.get() + 1);
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn empty_rat() -> MonsterType {
        MonsterType {
            name: "Rat".into(),
            filename: "rat.xml".into(),
            name_description: "a rat".into(),
            race: "blood".into(),
            experience: 5,
            carry_strength: None,
            speed: 27,
            health_now: 20,
            health_max: 20,
            outfit: MonsterOutfit {
                corpse_id: 2813,
                ..MonsterOutfit::default()
            },
            flags: MonsterTypeFlags::default(),
            mana_cost: 0,
            loot: Vec::new(),
            attack_spells: Vec::new(),
            defenses: MonsterDefenses {
                armor: Some(1),
                defense: Some(3),
                spells: Vec::new(),
                immunity_poison: false,
                immunity_fire: false,
                immunity_energy: false,
                immunity_life_drain: false,
                see_invisible: false,
                immunity_physical: false,
                immunity_paralyze: false,
                immunity_outfit: false,
            },
            max_summons: 0,
            summons: Vec::new(),
            talk_texts: Vec::new(),
        }
    }

    #[test]
    fn finish_monster_spawn_fires_spawned_hook() {
        let mut world = minimal_world();
        let cid = insert_monster(&mut world, "Rat", Position::new(50, 50, 7), 100);
        let shared = Rc::new(Cell::new(0u32));
        world.events = std::rc::Rc::new(HookRc(shared.clone()));
        world.finish_monster_spawn(cid, &empty_rat().loot, false, false);
        assert_eq!(shared.get(), 1);
    }
}
