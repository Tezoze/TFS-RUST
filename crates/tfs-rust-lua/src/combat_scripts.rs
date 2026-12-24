//! Script loaders for `data/scripts/weapons/*.lua` and `data/scripts/spells/**/*.lua`.
//!
//! PC-2b: drains `PendingWeapon` / `PendingSpell` entries from the Lua runtime's
//! `_pending_weapons` / `_pending_spells` global tables into `WeaponRegistry` /
//! `SpellRegistry` on `tfs-rust-content`.
//!
//! C++ reference: `weapons.cpp` `Weapons::load` (scans `data/weapons/scripts/`),
//! `spells.cpp` `Spells::load` (scans `data/spells/scripts/`).

use std::path::{Path, PathBuf};

use tfs_rust_common::enums::CombatType;
use tfs_rust_content::spells::{InstantSpellDef, SpellRegistry};
use tfs_rust_content::weapons::{DistanceWeaponDef, WandDef, WeaponRegistry};

use crate::LuaRuntime;
use crate::script_files::{plain_words, rune_key};
use crate::script_watch::ScriptType;
use crate::spell_combat_compile::{CompiledNativeSpellCombat, compile_native_spell_combats_in};
use crate::userdata::{PendingSpell, PendingWeapon};

/// All spells and runes, loaded again.
#[derive(Debug)]
pub struct ReloadedSpells {
    pub registry: SpellRegistry,
    /// The native versions of the simple scripts among them.
    pub combats: Vec<CompiledNativeSpellCombat>,
}

impl LuaRuntime {
    /// Load all weapon scripts from `data/scripts/weapons/*.lua`.
    /// Drains `_pending_weapons` into a `WeaponRegistry`.
    pub fn load_weapon_scripts(&mut self, data_dir: &Path) -> Result<WeaponRegistry, String> {
        let weapons_dir = data_dir.join("scripts/weapons");
        let lua_files: Vec<PathBuf> = self
            .files_in(&weapons_dir, false)
            .into_iter()
            .filter(|p| p.extension().is_some_and(|ext| ext == "lua"))
            .filter(|p| {
                // Skip files starting with `#` (TFS convention for example/disabled scripts).
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_none_or(|n| !n.starts_with('#'))
            })
            .collect();
        if lua_files.is_empty() {
            tracing::warn!("Weapons scripts dir not found: {}", weapons_dir.display());
            return Ok(WeaponRegistry::default());
        }

        // Initialize the pending buffer before loading scripts.
        self.lua
            .globals()
            .set(
                "_pending_weapons",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        self.lua
            .globals()
            .set(
                "_pending_weapon_callbacks",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        for path in &lua_files {
            let path_str = path.display().to_string();
            let result = match std::fs::read_to_string(path) {
                Ok(source) => self
                    .exec_script_file(&path_str, &path_str, &source, &[ScriptType::Weapon])
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            if let Err(e) = result {
                tracing::warn!("Failed to load weapon script {path_str}: {e}");
            }
        }

        // Drain pending weapons into the registry.
        let pending = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_weapons")
            .map_err(|e| e.to_string())?;
        let callbacks_table = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_weapon_callbacks")
            .map_err(|e| e.to_string())?;
        let mut registry = WeaponRegistry::default();
        for pair in pending.pairs::<i64, mlua::AnyUserData>() {
            let (idx, ud) = pair.map_err(|e| e.to_string())?;
            let pw = ud.borrow::<PendingWeapon>().map_err(|e| e.to_string())?;
            let callback_fn: Option<mlua::Function> =
                callbacks_table.get::<mlua::Function>(idx).ok();
            let has_callback = callback_fn.is_some();
            if let Some(func) = callback_fn {
                let reg_key = self
                    .lua
                    .create_registry_value(func)
                    .map_err(|e| e.to_string())?;
                self.register_weapon_callback(pw.item_id, reg_key);
                if matches!(pw.weapon_type, 1..=3 | 6) {
                    tracing::warn!(
                        item_id = pw.item_id,
                        "onUseWeapon runs only for distance weapons and ammunition; this one is \
                         a wand or a melee weapon"
                    );
                }
            } else {
                // The last script of an item decides, also when it has no onUseWeapon.
                self.forget_weapon_callback(pw.item_id);
            }
            match pw.weapon_type {
                6 => {
                    // WEAPON_WAND
                    registry.wands.insert(
                        pw.item_id,
                        WandDef {
                            item_id: pw.item_id,
                            level: pw.level,
                            mana_cost: pw.mana_cost,
                            element: pw.element,
                            damage_min: pw.damage_min,
                            damage_max: pw.damage_max,
                            vocations: pw.vocations.clone(),
                        },
                    );
                }
                5 | 7 => {
                    // WEAPON_DISTANCE / WEAPON_AMMO — PC-3a breakChance/action + onUseWeapon.
                    registry.distance.insert(
                        pw.item_id,
                        DistanceWeaponDef {
                            item_id: pw.item_id,
                            level: pw.level,
                            magic_level: pw.magic_level,
                            mana_cost: pw.mana_cost,
                            vocations: pw.vocations.clone(),
                            hit_chance: 0,
                            shoot_range: 0,
                            element: pw.element,
                            extra_element: CombatType::Physical,
                            break_chance: pw.break_chance,
                            consume_action: pw.consume_action,
                            has_on_use: pw.has_on_use || has_callback,
                        },
                    );
                }
                1..=3 => {
                    // WEAPON_SWORD / WEAPON_CLUB / WEAPON_AXE — melee; store minimally.
                    tracing::debug!("Melee weapon {} loaded (PC-2b struct only)", pw.item_id);
                }
                _ => {
                    tracing::warn!(
                        "Unknown weapon type {} for item {}",
                        pw.weapon_type,
                        pw.item_id
                    );
                }
            }
        }

        tracing::info!(
            "Loaded {} weapon scripts: {} wands, {} distance, {} melee",
            lua_files.len(),
            registry.wands.len(),
            registry.distance.len(),
            registry.melee.len()
        );

        // Clear the pending buffers.
        let _ = self
            .lua
            .globals()
            .set("_pending_weapons", self.lua.create_table().unwrap());
        let _ = self.lua.globals().set(
            "_pending_weapon_callbacks",
            self.lua.create_table().unwrap(),
        );

        Ok(registry)
    }

    /// Load all spell scripts from `data/scripts/spells/**/*.lua` (recursive).
    /// Also loads `data/scripts/spells/areas.lua` first (plain Lua table definitions).
    /// Drains `_pending_spells` into a `SpellRegistry`. A bad file costs only its own spells.
    pub fn load_spell_scripts(&mut self, data_dir: &Path) -> Result<SpellRegistry, String> {
        let (registry, failures) = self.load_spell_files(data_dir)?;
        for failure in failures {
            tracing::warn!("Failed to load spell script {failure}");
        }
        Ok(registry)
    }

    /// `/reload spells`: load every spell and rune again, with their native versions. When a
    /// file is bad nothing changes: the running spells and their `onCastSpell` stay.
    pub fn reload_spell_scripts(&mut self, data_dir: &Path) -> Result<ReloadedSpells, String> {
        if !data_dir.join("scripts/spells").is_dir() {
            return Err("there is no folder scripts/spells".into());
        }
        let globals = self.copy_globals().map_err(|e| e.to_string())?;
        let areas = self.forget_spell_areas().map_err(|e| e.to_string())?;
        let callbacks = self.take_spell_callbacks();
        let files = self.script_files();
        let loaded = self.load_spell_files(data_dir).and_then(|(spells, bad)| {
            if bad.is_empty() {
                Ok(spells)
            } else {
                Err(bad.join("; "))
            }
        });
        match loaded {
            Ok(registry) => {
                let combats = compile_native_spell_combats_in(
                    &self.paths_for(data_dir),
                    &self.script_files(),
                );
                Ok(ReloadedSpells { registry, combats })
            }
            Err(e) => {
                self.restore_spell_callbacks(callbacks);
                *self.script_files.get_mut() = files;
                self.restore_spell_areas(areas);
                self.restore_globals(&globals).map_err(|e| e.to_string())?;
                Err(e)
            }
        }
    }

    /// The spells of the files that load, and what is wrong with each of the others.
    fn load_spell_files(
        &mut self,
        data_dir: &Path,
    ) -> Result<(SpellRegistry, Vec<String>), String> {
        let spells_dir = data_dir.join("scripts/spells");
        if !spells_dir.exists() {
            tracing::warn!("Spells scripts dir not found: {}", spells_dir.display());
            return Ok((SpellRegistry::default(), Vec::new()));
        }

        // Initialize the pending buffer.
        self.lua
            .globals()
            .set(
                "_pending_spells",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // PC-3a: Initialize the parallel callback buffer for `__newindex`-captured
        // `onCastSpell` functions.
        self.lua
            .globals()
            .set(
                "_pending_spell_callbacks",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let mut failures = Vec::new();
        if let Err(e) = self.load_spell_areas(data_dir) {
            failures.push(format!("areas.lua: {e}"));
        }

        // PC-3a Phase 1: Load `data/lib/core/*.lua` + `data/scripts/functions.lua`
        // before spell scripts. `Creature:addAttributeCondition` is Lua;
        // `Player:conjureItem` is native userdata.
        // Gap 5a: lib-stage failures propagate (fatal); per-spell loads below
        // stay warn-and-continue.
        crate::actions::load_data_lib(self, data_dir).map_err(|e| e.to_string())?;

        // Recursively collect all .lua files (excluding areas.lua and #example.lua).
        let mut lua_files: Vec<PathBuf> = self.files_in(&spells_dir, true);
        lua_files.retain(|p| {
            p.extension().is_some_and(|ext| ext == "lua")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n != "areas.lua" && !n.starts_with('#'))
        });

        self.script_files.get_mut().forget_spells();
        // The file each pending spell came from, by its place in the list.
        let mut sources: Vec<&Path> = Vec::new();
        for path in &lua_files {
            let path_str = path.display().to_string();
            // One unreadable file (another encoding, a dead link) must not cost every spell.
            let result = match std::fs::read_to_string(path) {
                Ok(source) => self
                    .exec_script_file(&path_str, &path_str, &source, &[ScriptType::Spell])
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            if let Err(e) = result {
                failures.push(format!("{path_str}: {e}"));
            }
            let pending: mlua::Table = self
                .lua
                .globals()
                .get("_pending_spells")
                .map_err(|e| e.to_string())?;
            sources.resize(pending.raw_len(), path);
        }

        // Drain pending spells into the registry.
        let pending = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_spells")
            .map_err(|e| e.to_string())?;
        // PC-3a: Drain the parallel callback table (functions captured via `__newindex`).
        let callbacks_table = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_spell_callbacks")
            .map_err(|e| e.to_string())?;
        let mut registry = SpellRegistry::default();
        for pair in pending.pairs::<i64, mlua::AnyUserData>() {
            let (idx, ud) = pair.map_err(|e| e.to_string())?;
            let ps = ud.borrow::<PendingSpell>().map_err(|e| e.to_string())?;
            let source = usize::try_from(idx - 1).ok().and_then(|i| sources.get(i));
            let source: &Path = source.copied().unwrap_or(&spells_dir);
            let key = if ps.is_rune() {
                rune_key(ps.rune_id)
            } else {
                ps.words.to_ascii_lowercase()
            };

            // PC-3a: If a callback function was captured via `__newindex`,
            // store its `RegistryKey` on the `LuaRuntime` keyed by spell words.
            let callback_fn: Option<mlua::Function> =
                callbacks_table.get::<mlua::Function>(idx).ok();
            match (&ps.rule, callback_fn.is_some()) {
                (Some(rule), true) if !rule.only_checks() => tracing::warn!(
                    "{}: \"{}\" has a rule, so its onCastSpell does not run",
                    source.display(),
                    ps.name
                ),
                (Some(rule), false) if rule.only_checks() => tracing::warn!(
                    "{}: the rule of \"{}\" only checks; onCastSpell is missing",
                    source.display(),
                    ps.name
                ),
                (None, false) => tracing::warn!(
                    "{}: \"{}\" does nothing: it has no rule and no onCastSpell",
                    source.display(),
                    ps.name
                ),
                _ => {}
            }
            // The last file of a spell decides, also when it has no onCastSpell.
            self.forget_spell_callback(&key);
            if let Some(func) = callback_fn {
                let reg_key = self
                    .lua
                    .create_registry_value(func)
                    .map_err(|e| e.to_string())?;
                self.register_spell_callback(&key, reg_key);
            }
            if let Some(before) = self.script_files.get_mut().note_spell(&key, source) {
                tracing::warn!(
                    "{} replaces the spell of {}",
                    source.display(),
                    before.display()
                );
            }
            if ps.is_instant() {
                let def = InstantSpellDef {
                    id: ps.id,
                    name: ps.name.clone(),
                    words: ps.words.clone(),
                    level: ps.level,
                    magic_level: ps.magic_level,
                    mana: ps.mana,
                    mana_percent: ps.mana_percent,
                    mana_per_level: ps.mana_per_level,
                    reagent: ps.reagent,
                    soul: ps.soul,
                    group: ps.group,
                    cooldown: ps.cooldown,
                    group_cooldown: ps.group_cooldown,
                    is_premium: ps.is_premium,
                    is_aggressive: ps.is_aggressive,
                    need_target: ps.need_target,
                    need_weapon: ps.need_weapon,
                    need_learn: ps.need_learn,
                    is_self_target: ps.is_self_target,
                    has_param: ps.has_param,
                    has_player_name_param: ps.has_player_name_param,
                    need_direction: ps.need_direction,
                    range: ps.range,
                    vocations: ps.vocations.clone(),
                    on_cast_callback: ps.on_cast_callback.clone(),
                    rule: ps.rule.clone(),
                };
                // `exura` replaces `ex,ura`: players say the same words.
                let said = plain_words(&ps.words);
                let stays = |def: &InstantSpellDef| plain_words(&def.words) != said;
                registry.instant_by_words.retain(|_, def| stays(def));
                registry.instant_by_name.retain(|_, def| stays(def));
                registry
                    .instant_by_words
                    .insert(ps.words.to_ascii_lowercase(), def.clone());
                registry.instant_by_name.insert(ps.name.clone(), def);
            } else if ps.is_rune() {
                let def = tfs_rust_content::spells::RuneSpellDef {
                    name: ps.name.clone(),
                    rune_id: ps.rune_id,
                    charges: ps.charges,
                    level: ps.level,
                    magic_level: ps.magic_level,
                    mana: ps.mana,
                    group: ps.group,
                    cooldown: ps.cooldown,
                    group_cooldown: ps.group_cooldown,
                    is_aggressive: ps.is_aggressive,
                    need_target: ps.need_target,
                    rune_magic_level: ps.rune_magic_level,
                    allow_far_use: ps.allow_far_use,
                    block_walls: ps.block_walls,
                    check_floor: ps.check_floor,
                    block_solid: ps.block_solid,
                    block_creature: ps.block_creature,
                    is_pz_lock: ps.is_pz_lock,
                    cooldown_spell_time: ps.cooldown_spell_time,
                    range: ps.range,
                    vocations: ps.vocations.clone(),
                    on_cast_callback: ps.on_cast_callback.clone(),
                    rule: ps.rule.clone(),
                };
                registry.runes_by_id.insert(ps.rune_id, def.clone());
                registry.runes_by_name.insert(ps.name.clone(), def);
            }
        }

        let mut by_id: Vec<_> = registry.instant_by_name.values().collect();
        by_id.retain(|spell| spell.id != 0);
        by_id.sort_by(|a, b| (a.id, &a.name).cmp(&(b.id, &b.name)));
        for pair in by_id.windows(2).filter(|p| p[0].id == p[1].id) {
            tracing::warn!(
                "spells \"{}\" and \"{}\" both have spell:id({}); an NPC can teach only one",
                pair[0].name,
                pair[1].name,
                pair[0].id
            );
        }

        tracing::info!(
            "Loaded {} spell scripts: {} instant, {} runes",
            lua_files.len(),
            registry.instant_by_words.len(),
            registry.runes_by_id.len()
        );

        // Clear the pending buffers.
        let _ = self
            .lua
            .globals()
            .set("_pending_spells", self.lua.create_table().unwrap());
        let _ = self
            .lua
            .globals()
            .set("_pending_spell_callbacks", self.lua.create_table().unwrap());

        Ok((registry, failures))
    }
}

/// Recursively collect all `.lua` files in a directory.
#[cfg(test)]
pub(crate) fn collect_lua_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lua_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "lua") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_data_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn wands(version: impl Into<tfs_rust_common::MechanicsVersion>) -> WeaponRegistry {
        let data_root = workspace_data_root();
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .set_data_paths(tfs_rust_common::DataPaths::for_version(&data_root, version))
            .expect("data paths");
        runtime.load_weapon_scripts(&data_root).expect("weapons")
    }

    /// 8.60 loads `data/versions/860/scripts/weapons` over the base: the 8.1 wands.
    #[test]
    fn version_860_weapons_come_from_the_overlay() {
        use tfs_rust_common::ProtocolVersion;
        let v860 = wands(ProtocolVersion::V860);
        let decay = &v860.wands[&3072]; // wand of plague in 7.72
        assert_eq!(
            (
                decay.element,
                decay.damage_min,
                decay.damage_max,
                decay.level
            ),
            (CombatType::Death, 23, 37, 19)
        );
        let voodoo = &v860.wands[&8094];
        assert_eq!(
            (voodoo.element, voodoo.damage_min, voodoo.damage_max),
            (CombatType::Death, 56, 74)
        );
        assert_eq!(v860.wands[&8082].mana_cost, 13); // underworld rod
        assert_eq!(v860.wands.len(), 16);
        // The base files the overlay does not replace still load (distance weapons).
        let v772 = wands(ProtocolVersion::V772);
        assert_eq!(v860.distance.len(), v772.distance.len());
        let plague = &v772.wands[&3072];
        assert_eq!((plague.element, plague.damage_min), (CombatType::Earth, 27));
        assert!(!v772.wands.contains_key(&8094));
        assert_eq!(v772.wands.len(), 10);
        // The 8.0 burst arrow (data/versions/800) is scripted on 8.0 and 8.60 alike.
        let v800 = wands(ProtocolVersion::V800);
        assert!(v800.distance[&3449].has_on_use);
        assert!(v860.distance[&3449].has_on_use);
        assert_eq!(v800.wands.len(), 10, "the 8.1 wands stay off for 8.0");
    }

    /// 7.4: spears never break, the other thrown weapons break on every throw, hit or miss
    /// (the engine rolls the chance on both). Snowballs and ammunition are the 7.72 ones.
    #[test]
    fn only_spears_survive_a_throw_in_740() {
        use tfs_rust_common::{MechanicsVersion, ProtocolVersion};
        use tfs_rust_content::weapons::WeaponConsumeAction;
        const SPEAR: u16 = 3277;
        let old = wands(MechanicsVersion::V740);
        let base = wands(ProtocolVersion::V772);
        let rule = |r: &WeaponRegistry, id: u16| {
            let w = r.get_distance(id).unwrap_or_else(|| panic!("weapon {id}"));
            (w.consume_action, w.break_chance)
        };
        assert_eq!(rule(&old, SPEAR), (WeaponConsumeAction::Move, 0));
        assert_eq!(rule(&base, SPEAR), (WeaponConsumeAction::Move, 3));
        for (id, base_chance) in [(1781, 7), (3287, 10), (3298, 7)] {
            assert_eq!(rule(&old, id), (WeaponConsumeAction::Move, 100), "{id}");
            assert_eq!(rule(&base, id), (WeaponConsumeAction::Move, base_chance));
        }
        for id in [2992, 3446, 3447, 3450] {
            assert_eq!(rule(&old, id), rule(&base, id), "weapon {id}");
        }
        // Usable wands and rods came in 7.6.
        assert_eq!((old.wands.len(), base.wands.len()), (0, 10));
    }

    #[test]
    fn version_globals_follow_the_data_paths() {
        use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
        for (version, client, rules) in [
            (ProtocolVersion::V860.into(), 860, 860),
            (MechanicsVersion::V740, 772, 740),
        ] {
            let runtime = LuaRuntime::new().expect("runtime");
            runtime
                .set_data_paths(DataPaths::base(workspace_data_root(), version))
                .expect("data paths");
            let global = |name: &str| -> i64 { runtime.lua.globals().get(name).expect("global") };
            assert_eq!(global("CLIENT_VERSION"), client);
            assert_eq!(global("MECHANICS_VERSION"), rules);
        }
    }

    /// Integration test: all spell scripts in `data/scripts/spells/` load
    /// without Lua errors. This catches missing constants, missing userdata
    /// methods, and broken `Condition`/`Combat`/`Spell` API surface.
    #[test]
    fn spell_scripts_load_without_errors() {
        let data_root = workspace_data_root();
        let spells_dir = data_root.join("scripts/spells");
        if !spells_dir.exists() {
            return;
        }

        let mut runtime = LuaRuntime::new().expect("runtime");
        let registry = runtime
            .load_spell_scripts(&data_root)
            .expect("spell scripts should load");

        // Should have loaded both instant and rune spells.
        assert!(
            !registry.instant_by_words.is_empty(),
            "should have instant spells"
        );
        assert!(
            !registry.runes_by_id.is_empty(),
            "should have rune spells — check for load errors above"
        );
    }

    /// Every shipped rune's aggressive flag matches `SpellList[n].Flags & 1`
    /// (magic.cc:800 `IsAggressiveSpell`, flags from InitSpells magic.cc:4420+).
    #[test]
    fn shipped_rune_aggressive_flags_match_corpus() {
        let data_root = workspace_data_root();
        if !data_root.join("scripts/spells").exists() {
            return;
        }
        let mut runtime = LuaRuntime::new().expect("runtime");
        let registry = runtime
            .load_spell_scripts(&data_root)
            .expect("spell scripts should load");

        // (rune TypeID, corpus aggressive)
        let expected: &[(u16, bool)] = &[
            (3152, false), // intense healing
            (3160, false), // ultimate healing
            (3174, true),  // light magic missile
            (3198, true),  // heavy magic missile
            (3177, true),  // convince creature
            (3178, false), // chameleon
            (3189, true),  // fireball
            (3191, true),  // great fireball
            (3192, true),  // firebomb
            (3200, true),  // explosion
            (3155, true),  // sudden death
            (3188, true),  // fire field
            (3172, true),  // poison field
            (3164, true),  // energy field
            (3190, true),  // fire wall
            (3148, false), // destroy field
            (3153, false), // antidote rune
            (3176, true),  // poison wall
            (3166, true),  // energy wall
            (3195, true),  // soulfire
            (3165, true),  // paralyze
            (3149, true),  // energybomb
            (3179, true),  // envenom
            (3197, true),  // desintegrate
            (3203, true),  // animate dead
            (3180, true),  // magic wall
            (3173, true),  // poisonbomb
        ];
        assert_eq!(registry.runes_by_id.len(), expected.len());
        for &(rune_id, aggressive) in expected {
            let rune = registry
                .runes_by_id
                .get(&rune_id)
                .unwrap_or_else(|| panic!("rune {rune_id} not loaded"));
            assert_eq!(
                rune.is_aggressive, aggressive,
                "rune {} ({rune_id}) aggressive flag",
                rune.name
            );
        }
    }

    /// `CastSpell` / `RuneSpell` (magic.cc:3395-3407, 3659-3665) check level, not ML:
    /// Magic Rope (76) and Chameleon conjure (14) need magic level 0.
    #[test]
    fn magic_rope_and_chameleon_conjure_need_no_magic_level() {
        let data_root = workspace_data_root();
        if !data_root.join("scripts/spells").exists() {
            return;
        }
        let mut runtime = LuaRuntime::new().expect("runtime");
        let registry = runtime
            .load_spell_scripts(&data_root)
            .expect("spell scripts should load");
        for name in ["Magic Rope", "Chameleon"] {
            let spell = registry
                .instant_by_name
                .get(name)
                .unwrap_or_else(|| panic!("{name} not loaded"));
            assert_eq!(spell.magic_level, 0, "{name} magic level");
        }
    }

    fn spells(version: tfs_rust_common::ProtocolVersion) -> SpellRegistry {
        let data_root = workspace_data_root();
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .set_data_paths(tfs_rust_common::DataPaths::for_version(&data_root, version))
            .expect("data paths");
        runtime.load_spell_scripts(&data_root).expect("spells")
    }

    /// Every spell name a `data/versions/<version>/scripts/spells` file registers.
    fn overlay_spell_names(version: &str) -> Vec<String> {
        let dir = workspace_data_root().join(format!("versions/{version}/scripts/spells"));
        let mut files = Vec::new();
        collect_lua_files(&dir, &mut files);
        let mut names = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).expect("read");
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("spell:name(\"") {
                    names.push(rest.trim_end_matches("\")").to_string());
                }
            }
        }
        names
    }

    /// The 8.60 overlay: new 8.0-8.60 spells and runes, the changed words, mana and
    /// levels (TibiaWiki before 2010-08-23), and the spells 8.1 removed. 7.72 keeps
    /// its own spells.
    #[test]
    fn version_860_spells_come_from_the_overlay() {
        use tfs_rust_common::ProtocolVersion;
        let v860 = spells(ProtocolVersion::V860);
        let v772 = spells(ProtocolVersion::V772);

        // Every overlay file loaded (a Lua error leaves its spell out).
        let mut names = overlay_spell_names("860");
        names.extend(overlay_spell_names("800"));
        for name in names {
            assert!(
                v860.instant_by_name.contains_key(&name),
                "8.60 spell {name} did not load"
            );
        }

        // (words, name, mana, level, premium)
        let instants: &[(&str, &str, u32, u32, bool)] = &[
            ("ex,ori", "Berserk", 115, 35, true),
            ("ex,ori, gran", "Fierce Berserk", 340, 70, true),
            ("ex,ori, mas", "Groundshaker", 160, 33, true),
            ("ex,ori, hur", "Whirlwind Throw", 40, 15, true),
            ("ex,ori, con", "Ethereal Spear", 25, 23, true),
            ("ex,ori, vis", "Energy Strike", 20, 12, true),
            ("ex,ori, flam", "Flame Strike", 20, 14, true),
            ("ex,ori, frigo", "Ice Strike", 20, 15, true),
            ("ex,ori, tera", "Terra Strike", 20, 13, true),
            ("ex,ori, mort", "Death Strike", 20, 16, true),
            ("ex,ori, san", "Divine Missile", 20, 40, true),
            ("ex,evo, vis, lux", "Energy Beam", 40, 23, false),
            (
                "ex,evo, gran, vis, lux",
                "Great Energy Beam",
                110,
                29,
                false,
            ),
            ("ex,evo, vis, hur", "Energy Wave", 170, 38, false),
            ("ex,evo, flam, hur", "Fire Wave", 25, 18, false),
            ("ex,evo, frigo, hur", "Ice Wave", 25, 18, false),
            ("ex,evo, tera, hur", "Terra Wave", 210, 38, false),
            ("ex,evo, mas, san", "Divine Caldera", 160, 50, true),
            ("ex,evo, gran, mas, frigo", "Eternal Winter", 1200, 60, true),
            ("ex,evo, gran, mas, tera", "Wrath of Nature", 770, 55, true),
            ("ex,evo, gran, mas, flam", "Hell's Core", 1200, 60, true),
            ("ex,evo, gran, mas, vis", "Rage of the Skies", 650, 55, true),
            ("ex,ura", "Light Healing", 20, 9, false),
            ("ex,ura, gran", "Intense Healing", 70, 11, false),
            ("ex,ura, vita", "Ultimate Healing", 160, 20, false),
            ("ex,ura, sio", "Heal Friend", 140, 18, true),
            ("ex,ura, san", "Divine Healing", 210, 35, true),
            ("ex,ana, mort", "Wound Cleansing", 65, 30, true),
            ("ex,ana, pox", "Cure Poison", 30, 10, false),
            ("ut,ani, tempo, hur", "Charge", 100, 25, true),
            ("ex,evo, con, hur", "Conjure Sniper Arrow", 160, 24, true),
            ("ex,evo, con, grav", "Conjure Piercing Bolt", 180, 33, true),
            ("ex,eta, con", "Enchant Spear", 350, 45, true),
            ("ex,evo, con, vis", "Conjure Power Bolt", 700, 59, true),
            ("ad,ori, vis", "Heavy Magic Missile", 350, 25, false),
            ("ad,ori, min, vis", "Light Magic Missile", 120, 15, false),
            ("ad,ori, gran, mort", "Sudden Death", 985, 45, false),
            ("ad,ori, frigo", "Icicle", 460, 28, true),
            ("ad,ori, mas, frigo", "Avalanche", 530, 30, false),
            ("ad,ori, tera", "Stalagmite", 350, 24, false),
            ("ad,ori, mas, tera", "Stone Shower", 430, 28, true),
            ("ad,ori, mas, vis", "Thunderstorm", 430, 28, true),
            ("ad,ori, san", "Holy Missile", 300, 27, true),
            ("ad,evo, grav, vita", "Wild Growth", 600, 27, true),
            ("ad,evo, mas, hur", "Explosion", 570, 31, false),
        ];
        for &(words, name, mana, level, premium) in instants {
            let s = v860
                .instant_by_words
                .get(words)
                .unwrap_or_else(|| panic!("8.60 has no \"{words}\""));
            assert_eq!(
                (s.name.as_str(), s.mana, s.level, s.is_premium),
                (name, mana, level, premium),
                "{words}"
            );
        }
        // 8.1 separate exhaustion groups.
        let strike = &v860.instant_by_words["ex,ori, vis"];
        assert_eq!(
            (strike.group, strike.group_cooldown, strike.range),
            (1, 2000, 3)
        );
        assert!(strike.need_target && strike.need_direction);
        let heal = &v860.instant_by_words["ex,ura"];
        assert_eq!((heal.group, heal.group_cooldown), (2, 1000));

        // (rune id, charges, magic level, level)
        let runes: &[(u16, u32, u32, u32)] = &[
            (3174, 10, 0, 15), // light magic missile
            (3198, 10, 3, 25), // heavy magic missile
            (3179, 10, 3, 24), // stalagmite (the 7.72 envenom item)
            (3189, 5, 4, 27),  // fireball
            (3158, 5, 4, 28),  // icicle
            (3182, 5, 4, 27),  // holy missile
            (3155, 3, 15, 45), // sudden death
            (3191, 4, 4, 30),  // great fireball
            (3161, 4, 4, 30),  // avalanche
            (3202, 4, 4, 28),  // thunderstorm
            (3175, 4, 4, 28),  // stone shower
            (3200, 6, 6, 31),  // explosion
            (3156, 2, 8, 27),  // wild growth
            (3195, 3, 7, 27),  // soulfire
            (3152, 1, 1, 15),  // intense healing rune
        ];
        for &(id, charges, magic_level, level) in runes {
            let r = v860
                .runes_by_id
                .get(&id)
                .unwrap_or_else(|| panic!("8.60 has no rune {id}"));
            assert_eq!(
                (r.charges, r.rune_magic_level, r.level),
                (charges, magic_level, level),
                "rune {id}"
            );
        }
        assert!(v860.runes_by_id[&3189].need_target); // 8.0 fireball: one target
        assert_eq!(v860.runes_by_id[&3198].group, 1);
        assert_eq!(v860.runes_by_id[&3152].group, 2);

        // Removed in 8.1; 7.72 still has them.
        for words in ["ex,evo, gran, mas, pox", "ex,evo, grav, vita"] {
            assert!(!v860.instant_by_words.contains_key(words), "{words}");
            assert!(v772.instant_by_words.contains_key(words), "{words}");
        }
        for name in [
            "Poison Storm",
            "Ultimate Explosion",
            "Force Strike",
            "Envenom",
        ] {
            assert!(!v860.instant_by_name.contains_key(name), "{name}");
            assert!(v772.instant_by_name.contains_key(name), "{name}");
        }
        // 7.72 is untouched by the overlay.
        assert_eq!(v772.instant_by_words["ex,ori, mort"].name, "Force Strike");
        assert_eq!(v772.instant_by_words["ex,ura"].mana, 25);
        assert_eq!(v772.runes_by_id[&3179].charges, 1); // envenom
        assert!(!v772.instant_by_words.contains_key("ex,ori, frigo"));
        assert!(!v772.runes_by_id.contains_key(&3158));
        assert_eq!(v772.instant_by_words["ex,ura"].group, 0);
    }

    /// 8.0 spells from `data/versions/800`: the 2007 mana where it differs from 8.60
    /// (Berserk 120, Ethereal Spear 35) and no 8.1 exhaustion groups.
    #[test]
    fn version_800_spells_come_from_the_overlay() {
        use tfs_rust_common::ProtocolVersion;
        let v800 = spells(ProtocolVersion::V800);
        let v772 = spells(ProtocolVersion::V772);
        let v860 = spells(ProtocolVersion::V860);
        for name in overlay_spell_names("800") {
            assert!(
                v800.instant_by_name.contains_key(&name),
                "8.0 spell {name} did not load"
            );
        }
        // (name, mana, level)
        let instants: &[(&str, u32, u32)] = &[
            ("Berserk", 120, 35),
            ("Fierce Berserk", 340, 70),
            ("Groundshaker", 160, 33),
            ("Whirlwind Throw", 40, 15),
            ("Ethereal Spear", 35, 23),
            ("Conjure Sniper Arrow", 160, 24),
            ("Conjure Piercing Bolt", 180, 33),
            ("Enchant Spear", 350, 45),
        ];
        for &(name, mana, level) in instants {
            let s = v800
                .instant_by_name
                .get(name)
                .unwrap_or_else(|| panic!("8.0 has no {name}"));
            assert_eq!((s.mana, s.level), (mana, level), "{name}");
            assert_eq!(s.group, 0, "{name}: no 8.1 groups");
            assert!(s.is_premium, "{name}");
            // Berserk is older (7.72 has it with a level-based cost); the rest is new in 8.0.
            if name != "Berserk" {
                assert!(!v772.instant_by_name.contains_key(name), "{name} on 7.72");
            }
            // Same words as 8.60.
            assert_eq!(s.words, v860.instant_by_name[name].words, "{name}");
        }
        assert_eq!(v800.instant_by_name["Enchant Spear"].cooldown, 1000);
        assert_eq!(v800.instant_by_name["Ethereal Spear"].range, 7);
        // 8.1 spells and the 8.1 rework stay off for 8.0.
        for name in [
            "Ice Strike",
            "Terra Strike",
            "Divine Missile",
            "Wound Cleansing",
        ] {
            assert!(!v800.instant_by_name.contains_key(name), "{name}");
        }
        assert!(v800.instant_by_name.contains_key("Force Strike"));
        assert_eq!(
            v800.instant_by_name["Light Healing"].mana,
            v772.instant_by_name["Light Healing"].mana
        );
        // 8.60 keeps its own values over the 8.0 files.
        assert_eq!(v860.instant_by_name["Berserk"].mana, 115);
        assert_eq!(v860.instant_by_name["Ethereal Spear"].mana, 25);
        assert_eq!(v860.instant_by_name["Enchant Spear"].group, 2);
    }
}
