# 8.60 shard: feature timeline

Every feature a server has to support for the Tibia 8.60 client, with the client
version it first appeared in. Gate each feature on that version, the same way the
8.0 work does (`version.raw() >= 780`), so 7.72 and 8.0 keep their behaviour and
8.60 gets everything up to 860.

## Files

| File | What it holds |
|------|---------------|
| [TIBIAWIKI_UPDATES_780_860.md](TIBIAWIKI_UPDATES_780_860.md) | Every update from 7.8 to 8.60 from TibiaWiki and the tibia.com news, with sources and an ambiguity list. **Authority for dates.** |
| [WIRE_860.md](WIRE_860.md) | The 8.60 wire format: login, framing, every opcode, renumbered enums, proposed `ProtocolCaps`. Drafted from the TFS 1.8 downgrade, corrected against the real client. |
| [CLIENT_860_RECV.md](CLIENT_860_RECV.md) | Reverse engineering of the real 8.60 client: every packet it reads, with function addresses. **Authority for server→client bytes.** |
| [CLIENT_860_SEND.md](CLIENT_860_SEND.md) | Reverse engineering of the real 8.60 client: every packet it sends, login, framing, crypto, enums, `Tibia.dat` header. **Authority for client→server bytes.** |
| [ITEM_IDS_860.md](ITEM_IDS_860.md) | Why the 8.60 catalog sends different item ids, and how they were matched to the real client. |
| [DATA_OVERLAYS.md](DATA_OVERLAYS.md) | Per-version data folders (`data/versions/<v>/`): how 8.60 replaces scripts and creatures without copying the base. |
| [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md) | The 8.60 spells, runes and potions with their values and the TibiaWiki revision each comes from. |
| [MONSTERS_860.md](MONSTERS_860.md) | The 8.60 state of the 7.72 creatures (hit points, experience, elements, loot) from TibiaWiki as of 8.60, and the engine's element modifiers. |
| [NPC_TRADES_860.md](NPC_TRADES_860.md) | The 8.60 NPC trade windows from TibiaWiki as of 8.60: sources, mapping rules, unmatched names, skipped NPCs. |
| [BANK_860.md](BANK_860.md) | The 8.60 bank: rules and sources, the Lua and NPC API, offline transfers, the bankers. |
| [HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md) | House furniture kits and window shutters, the marriage, the Oracle and the Island of Destiny, the NPCs the 7.72 data lacks and their spawn entries. |
| [TFS860_ENGINE_CATALOG.md](TFS860_ENGINE_CATALOG.md) | The 8.60 systems in the TFS 1.8 downgrade with file references, the 8.60 value where the source differs, and vocation, outfit and channel tables. |

The 8.60 source tree is `reference/860src/` (the TFS 1.8 downgrade, protocol 8.60);
see [reference/README.md](../../reference/README.md).

## Rules for using these files

1. **Only 8.60.** The shard gets what Tibia had at client 8.60 and nothing else. The
   TFS 1.8 downgrade also carries later Tibia features and OT-only systems; none of
   them are ported, and these files leave them out.
2. **TibiaWiki decides the version, the real client decides the bytes.** The
   downgrade often runs 8.60 systems with later numbers (spell formulas, attack speed,
   shared-exp bonus, blessing slots). Take neither mechanics nor bytes from it
   without checking the client files.
3. **Mechanics stay the 7.72 corpus unless an update changed them.** An update in
   this table that changed a mechanic is a `MechanicsProfile` field or a
   `data/formulas/860.lua` knob, not a codec branch.
4. **Protocol gates come from OTClient**, because TibiaWiki does not document
   packets. Lines marked *inferred* need a real client capture.

## Where a gate lives

| Kind | Seam | Example |
|------|------|---------|
| Wire | `ProtocolCaps` field (`tfs-rust-common/src/protocol_version.rs`) | `hotkey_object_use: version.raw() >= 780` |
| Mechanic | `MechanicsProfile` field + `data/formulas/<ver>.lua` | `stamina_max_minutes` |
| Content | data pack: items, spells, NPCs, monsters, map | potions, new spells |
| Website | out of scope for the server | world transfers, name rules |

## Feature timeline

"Rust today" is the state of TFS-RUST when this file was written:
**done** = wired for 8.60 by the first shard pass (see *Implementation status* below);
**gated** = already behind the right version check; **gated wrong** = gated, but at
the wrong version or with `== 800` where it should be a `>=`; **shared** = the code
exists (usually from the 10.98 path) but has no era gate; **missing** = not
implemented; **check** = not verified.

### 7.8 (Aug 2006)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 780 | Outfit addons byte in outfit; new outfit window protocol | Wire | gated (`outfit_addons`, `>= 780`); byte tests `wire_860.rs` `outfit_window_with_addons_and_names`, `creature_update_packets` |
| 780 | Player icons are u16 | Wire | gated (`icons_u16`, `>= 780`); byte tests `wire_860.rs` `icons_are_u16_with_the_8_4_and_8_5_bits` |
| 780 | Stamina in the stats packet | Wire | done (`Codec800` `0xA0` sends `u16` minutes; `Codec860` keeps it); byte tests `wire_860.rs` `stats_have_u32_capacity_and_stamina` |
| 780 | Speaker level in talk packets (`GameMessageLevel`) | Wire | done (`Codec800` `0xAA` sends `u16` level; `Codec860` keeps it); byte tests `wire_860.rs` `speech_modes_and_tails_after_renumbering` |
| 780 | New fluid colour ids (`GameNewFluids`) | Wire | done (`liquid_color_800` in `Codec800` for 8.0 items). 8.60 sends the CipSoft fluid type itself in every item and in the shop (`ItemPackets800::V860`): the client keeps it and colours it only when drawing (0x5067a0 -> 0x4fec60), and a hotkey sends it back (`hotkey_use.rs`, `hotkey_fluid_860_tests.rs`), so fluids that share a colour are told apart (manafluid 10 is no longer wine 2; manafluid is obsolete from 8.1 but still exists, and 8.60 potions are plain items with no fluid byte); byte tests `wire_860.rs` `item_encoding_count_and_fluid_bytes`, `npc_trade_classic_layout` |
| 780 | Hotkeys hold objects; use on self / target / crosshair | Wire | gated (`hotkey_object_use`); fixed: a hotkey use is no longer rebound to a slot or window (`use_bound_772.rs`), so runes in a closed backpack work and "Using one of ..." is sent; sim `sim/860/runes/hotkey_battle_list`, `sim/800/runes/hotkey_battle_list` (7.72 negative `_772`); byte tests `wire_860.rs` `every_client_packet_parses_exactly` |
| 780 | Runes aimed at creatures from the battle list | Wire | gated (`hotkey_object_use`); sim `sim/860/runes/hotkey_battle_list`, `sim/800/runes/hotkey_battle_list`, `hotkey_battle_list_772`; byte tests `wire_860.rs` `every_client_packet_parses_exactly` |
| 780 | Stamina: 56 h pool, half exp in last 14 h, none at 0, offline regen 1 min per 2 min | Mechanic | done (`stamina_max_minutes` gated `>= 780`); half experience at 14 h or less on creature kills, none at 0 (`stamina_rules.half_exp_minutes`, `death.rs` `stamina_share`; wiki `Stamina` rev 196009 and 321565, and the 8.60 client's stamina tooltip). 8.0 (`StaminaRules::V780`, `800.lua`): half exp at 14 h, a minute per kill, regen only offline, 1 min per 2 min with no delay (`Stamina` rev 48409, 2007-04); 8.60 keeps its 8.41/8.55 rules. Death does not touch stamina: no 2007 or 2010 page (`Death`, `Stamina`, `Blessings`) names a stamina rule at death, so none is simulated |
| 780 | Loot protection: 10 s for top damage dealer or their party | Mechanic | done for 8.0 and 8.60 (`pvp_rules.loot_protection_ms` 10 000 from 780 news 394/399; `PvpRules::for_version` `>= 780`; `pvp_rules.rs` `protect_corpse_loot`; opening, moving and looting inside the corpse refused) |
| 780 | Spawn blocking only counts the same floor | Mechanic | done for 8.0 and 8.60 (`pvp_rules.spawn_block_same_floor`, `spawn/placement.rs`); sim `sim/800/monsters/spawn_block_other_floor`, `spawn_block_same_floor`, `sim/860/monsters/spawn_block_other_floor` (7.72 negative `spawn_block_other_floor_772`) |
| 780 | Skinning and dusting (Obsidian Knife, Blessed Wooden Stake) | Content | done for 8.0 and 8.60 (`data/versions/800/scripts/actions/tools/skinning.lua`; `Skinning` rev 121730, `Obsidian Knife` rev 128387, `Stake` rev 113225 (2007) agree with 8.60; chances from TFS, the wiki has none). The body must be in its first decay state and at least 10 s old: "You can skin the body 10 seconds after its death and before it starts to rot" (`Skinning` rev 121730), "starting 10 seconds after death and before the body gets in the second state of decay" (rev 265644); the age is the type's duration (`ItemType:getDuration()`) minus the time left (`getAttribute(ITEM_ATTRIBUTE_DURATION)` now answers the time left while decaying, as TFS). Ice carving: four cuts turn an ice cube 7441 into an ice mammoth 7446 (7442, 7444, 7445 between), each cut 30 / 20 / 10 / 5% or the cube breaks (`Obsidian Knife` rev 128387 and 321494, `Ice Mammoth` rev 129041 and 319667). See [MONSTERS_860.md](MONSTERS_860.md). The Obsidian Knife (5908) and Blessed Wooden Stake (5942) are multi-use ("use with") in the 8.60 Tibia.dat but were not in the 8.0 and 8.60 catalogs, so the client's use-with packet was dropped: both catalogs now flag them `Useable` (`FIXES_860`); simulations `sim/{800,860}/items/skinning_minotaur`, `dusting_vampire`, `ice_carving` |
| 780 | Busy boat captains still serve "bring me to" (premium) | Content | done for 8.60: from 8.2 no NPC is ever busy (see the 820 NPC channel row). Done for 8.0: `data/versions/800/npc/lib/busy_800.lua` wraps `NpcDialogue` and adds BUSY rules built from each NPC's own price/topic and "yes" travel rules: `BUSY,"bring","me","to",<city>` pays and travels at once for premium players, without ending the captain's talk with his partner (23 boat, ferry, steamship and carpet NPCs). Source: `Updates/7.8` ("If a boat or carpet NPC is busy, players can say "Please bring me to city"", page first written 2012, rev 453121; news 394), `Boat` rev 126364 (premium) |

### 7.81 / 7.82

Account deletion and recovery-key rules (website), the Linux client. Nothing for the server.

### 7.9 (Dec 2006)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 790 | Writable items carry the last-written date | Wire | gated (`container/ui.rs`, `>= 790`); fixed: writing now stamps the date (`EditText`, `>= 790`; it was never set); sim `sim/860/text/written_date`, `sim/800/text/written_date`, `written_date_772`; byte tests `wire_860.rs` `text_window_with_date_and_bare_item_id` |
| 790 | Quest log window (`0xF0` / `0xF1`) | Wire | done (`caps.quest_log`); sim `sim/860/quests/questlog_update_and_contents` (`0xF0` / `0xF1` bytes; the lab loads `data/XML/quests.xml`); byte tests `wire_860.rs` `quest_log_and_quest_line` |
| 790 | Quest-line advance message on storage change | Mechanic | gated (`npc/host.rs`, `< 790`). Direction checked: "Your questlog has been updated." from 790 on, silent on 7.72 (TFS text; the 2010 wiki quotes none); sim `sim/860/quests/questlog_update_and_contents`, `sim/800/quests/questlog_update`, `questlog_update_772` |
| 790 | "You are dead" dialog (`0x28`) | Wire | done (`caps.death_dialog`; `Updates/7.9` rev 257208); byte tests `wire_860.rs` `death_dialog_is_one_byte`. Simulations `sim/800/death/item_loss`, `sim/860/death/penalty_curve_level_50`; 7.72 side `sim/800/death/no_bag_no_dialog_772` |
| 790 | Empty bag in an empty backpack slot after death | Mechanic | done (`lifecycle.rs` `grant_empty_backpack_bag`, none `< 790`; `Updates/7.9` rev 257208). Simulations `sim/800/death/item_loss`, `sim/860/death/penalty_curve_level_50`, `red_skull_full_loss`; 7.72 side `sim/800/death/no_bag_no_dialog_772` |
| 790 | Outfit window shows the outfit name | Wire | done (`send_outfit_window_860` sends names); byte tests `wire_860.rs` `outfit_window_with_addons_and_names` |
| 790 | Bank: deposit, withdraw, transfer; rent and bids paid from the bank | Mechanic | done for the account on 8.0 and 8.60: 7 bankers, catalog `data/versions/800/npc/catalogs/bank_800.lua` (key `bank-800`), transfers to online and offline characters (`Bank` rev 121729, `Bank Account` rev 121721; [BANK_860.md](BANK_860.md)); rent and bids: shared house code; the 8 bankers the 7.72 data lacks are in the 860 overlay ([HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md)) |
| 790 | House furniture is player-placed; window shutters | Content | done for 8.60 ([HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md)): the 7.9-8.5 kits (armor and weapon racks, oven, bookcase, chimney, crystal table, snowman, lizard weapon rack, dragon statue and throne) unpack only in a house like the 7.72 packages (`Furniture Package` rev 136978); shutter windows open and close from inside the house (`Windows` rev 226215); bed modification kits (rev 271735). No wrapping back: no 2010 source. The 7.72 map has the old permanent furniture and no shutter windows; the scripts act on the 8.60 items of a newer map |
| 790 | Slime poison weaker, cannot kill | Content | done for 8.0 and 8.60 (`data/versions/800/scripts/actions/other/fluids.lua`: a poison field's poison, `DAMAGE_NONLETHAL`; `Updates/7.9` rev 128289, `Slime (Liquid)` rev 113953). A poison is saved with the character like every 7.72 skill timer (`TSkill::Save`, `crplayer.c:1249`), and its `non_lethal` mark with it (attribute 201), so a slime poison stays harmless after a relog |
| 790 | Rookgaard trade channel (no-vocation only) | Mechanic | done for 8.0 and 8.60: `data/versions/800/scripts/chatchannels`: Trade only with a vocation, Trade-Rookgaard (id 8) only without, both for senior tutors and up, one line per 2 minutes (`Updates/7.9` rev 128289, `Trade Channel` rev 120522, `Channels` rev 117261 (2007); 2010 revs 257208 and 296717 agree). The names were "Trade" and "Trade-Rookgaard" until Dec 2010 |
| 790 | Healers heal while busy | Content | done for 8.60: from 8.2 no NPC is ever busy (see the 820 NPC channel row). Done for 8.0 (`busy_800.lua`): the healer's own BUSY `heal$` rules, or BUSY copies of its `heal$` rules, go before its BUSY `!` Nop (in 7.72 that `!` rule always won, so no healer healed while busy); 23 healers (`Updates/7.9` rev 128289: "All Healers will heal the character when BUSY") |

### 7.92

Anniversary items and raids only (content).

### 8.0 (Jun 2007)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 800 | Weapon damage driven by skill, small level bonus | Mechanic | gated (`attack_tuning`, `== 800`); code is `>= 800` (860 too). No sim: no wiki source gives 8.0 melee or distance ranges (2007 `Formulae` rev 128170 calls its formula inaccurate) |
| 800 | Spell damage driven by magic level | Mechanic | gated (`spell_coeff`, `== 800`); fixed: the natively run 7.72 damage runes used the 7.72 scale on 8.0 (`rune/combat_772.rs` now calls `spell_damage`); sim `sim/800/spells/rune_damage_magic_level` (800.lua values, no wiki number; 7.72 negative `_772`) |
| 800 | Healing unchanged in 8.0 | Mechanic | gated (`heal_coeff` keeps 7.72 scale); sim `sim/800/spells/healing_unchanged`, `healing_unchanged_772` |
| 800 | Berserk: flat mana, scales with weapon and skill | Mechanic | gated (`berserk`, `== 800`) |
| 800 | Weapon and ammo level requirements (damage penalty below) | Mechanic | done for 8.0 and 8.60 (`weapon_under_level_percent` 50 `>= 800`: below the weapon's or ammo's level the attack is halved instead of refused; the 2007 and 2010 wiki give no figure, so 50% is from TFS 8.60). Levels: 860 catalog from TibiaWiki as of 8.60; 800 catalog (`data/versions/800/item_changes.ron`, hand-patched) from the 2007 pages, e.g. heavy mace 85, warlord sword 110 (2010: 70 and 120). Look text "It can only be wielded properly by knights of level 55 or higher" with the rule (`item_look_description_with`; Diamond Sceptre rev 281962, Shield of Corruption rev 321369, Speed Set rev 311498); 7.72 keeps "wielded by" |
| 800 | Two-handed weapons knight-only (except staves and polearms) | Content | done (vocations in the 860 catalog, `REQUIREMENTS_860` in `build_items_860.py`, TibiaWiki as of 8.60; the 800 catalog from the 2007 pages) |
| 800 | Weapon extra-defense modifier | Mechanic | done for 8.0 and 8.60 (`weapon_extra_defense` `>= 800`, news 536; values in both catalogs, 800 from the 2007 `defensemod` fields). The look now shows it, "Def:18 +1" (`Defense Modifier` rev 128990; it was left out of the 7.72-style look) |
| 800 | No two shields at once | Mechanic | done for 8.0 and 8.60 (`one_shield_only` `>= 800`) |
| 800 | Thrown spears and ammo stay in hand | Mechanic | done for 8.0 and 8.60 (`thrown_weapons_stay` `>= 800`: a thrown weapon that does not break comes back; Spear rev 298402) |
| 800 | Arrow and bolt damage uses distance skill (incl. Burst Arrow) | Mechanic | done (missiles already use distance; Burst Arrow attack 28 in `data/versions/800/scripts/weapons/burst_arrow.lua`, rev 126101 (2007) and 301254 (2010)). Fixed: `COMBAT_FORMULA_SKILL` rolled the burst arrow with skill 0 (the ammunition has no skill in `getWeaponSkill`), so it took 1-2 hit points; it now takes the distance skill (`get_player_weapon_combat_params`; `sim/{800,860}/combat/burst_arrow`) |
| 800 | Find Person costs mana when target offline; Heal Friend needs line of sight | Content | done for 8.0 and 8.60 (`spell_rules_2007` `>= 800`; `Find Person` rev 111694, `Heal Friend` rev 120147); sim `sim/{800,860,772}/spells/find_person_offline`, `heal_friend_wall` |
| 800 | New spells: exori hur, exori mas, exori gran, exori con, exeta con, exevo con hur, exevo con grav | Content | done for 8.0 and 8.60 (`data/versions/800/scripts/spells`, 2007 revs; no 8.1 groups below 810). 8.0 values: Berserk 120 mana (rev 120110), Ethereal Spear 35 mana (rev 124408); 8.60 overrides with 115 and 25. Damage formulas are the 2010 ones: no 2007 page gives one; sim `sim/{800,860}/spells/knight_spells`, `ethereal_spear`, `sim/{800,860}/conjure` |
| 800 | Skill and magic-level potions (Ice Islands quest flasks) | Content | done for 8.0 and 8.60 (`skill_conditions` `>= 800`). 8.0: `data/versions/800/scripts/actions/other/potions.lua`, Berserk +5 melee and fist, -10 shielding, 10 min (rev 122775); Bullseye +5 distance, -10 shielding, 30 min (rev 127946); Mastermind +3 magic level, sorcerers and druids (rev 113724; 10 min from 2010). Health and mana potions are 8.1. 8.60 overrides the file; sim `sim/{800,860}/potions/skill_potions`, `skill_potion_duration` |

`formulas.rs` keys 8.0 tuning on `== 800` and the 7.8 to 8.0 rules on `>= 780` / `>= 800`.
most of these carried on, but heals changed in 8.1, and stamina changed in 8.41 and 8.55.

### 8.1 (Dec 2007)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 810 | Element system: earth (poison deals direct damage), ice, holy, death | Mechanic | done. "Poison became a part of the new Earth element" (`Updates/8.10` rev 282785); the poisoned condition stays (`Poisoned` rev 230939, `Poison Field` rev 307074: 5 on contact, then ticks). The 7.72 poison damage type is `CombatType::Earth`, so fields, runes, creature attacks and every poison tick deal earth damage in all versions (same colour and effect); what 8.1 adds is gated: monster earth modifiers on hits and ticks (`monster_element_modifiers`, `>= 810`, test `poison_ticks_are_earth_damage_from_8_1`), earth protection, earth rods and the serpent sword / poison dagger earth part (860 catalog and weapons). Ice, holy and death have Lua combat types, hit effects and text colours |
| 810 | Creature element immunities, weaknesses, resistances; equipment absorb | Mechanic + Content | done (`monster_element_modifiers`; `elements` and ice / holy / death immunities in `data/versions/860/monster`, TibiaWiki as of 8.60; see [MONSTERS_860.md](MONSTERS_860.md)) |
| 810 | Conditions dazzled, freezing, cursed (+ icon bits) | Mechanic + Wire | done (`elemental_conditions` from 810: ice, holy and death damage over time, Lua `CONDITION_FREEZING` / `DAZZLED` / `CURSED`; icon bits 9 / 10 / 11 checked in the client). No creature in the 8.60 data applies them: none of the 155 2010 creature pages mentions freezing, dazzled or cursed (the data has only the 7.72 races, [MONSTERS_860.md](MONSTERS_860.md)); sim `sim/860/conditions/elemental_lua` (conditions added by a Lua chunk: icons, damage, end), `sim/800/conditions/elemental_lua`; byte tests `wire_860.rs` `icons_are_u16_with_the_8_4_and_8_5_bits` |
| 810 | Healing and attack spells on separate exhaust | Mechanic | done (`spellGroups` in `data/formulas/860.lua`; attack 2 s, healing and support 1 s; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)); sim `sim/860/spells/exhaust_groups`, `sim/800/spells/exhaust_shared` |
| 810 | Healing needs magic level (heal formula moves to `level/5 + ml*x + y`) | Mechanic | done (`heal_coeff` additive from 810; `860.lua`) |
| 810 | Potions replace life and mana fluids (level and vocation limits) | Content + Mechanic | done (`data/versions/860/scripts/actions/other/potions.lua`; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)); sim `sim/860/potions` (mana, great spirit, ultimate health, refusals, antidote, on another player), `sim/860/potion_health` |
| 810 | Enchanting gems and weapons at shrines | Content | done for 8.60 (`data/versions/860/scripts/actions/other/enchanting.lua`, keyed on the shrine, gem and weapon ids: a premium druid or sorcerer of level 30 charges a small gem of their element on its shrine for 300 mana and 2 soul; the charged gem makes the 15 enchantable weapons fiery, icy, earth or energy for 1000 charges, then they turn back, or the rainbow shield for 15 minutes; wiki `Enchanting` rev 275262, `Holy Shrines` rev 264379). The teleport archways to the shrines are plain map teleports: they come with the newer map. The four small gems are multi-use in the 8.60 Tibia.dat but were not in the catalog, so the client's use-with on a shrine was dropped: flagged `Useable` (`FIXES_860`; `sim/860/items/enchanting_*`, `enchanted_weapon_charges`) |
| 810 | Party shared experience: 2/3 level rule, 30 sqm of leader, ±1 floor, 2 min activity, equal split rounded up, stamina-reduced share, soul only if share ≥ level | Mechanic | done (`shared_exp`, `party.rs` `party_shares_experience`, `death.rs` `pool_shared_experience`; activity = attacking a non-summon monster or healing another member; starts off, the leader turns it on with `0xA8`; wiki `Updates/8.10` rev 282785, `Party` rev 230370) |
| 810 | Party shields show shared-exp states | Wire | done (`caps.party_shared_exp_shields`): 5 / 6 shared, 7 / 8 blinking on the member who stops it, 9 / 10 not shared; resent when the state changes. The client takes 0-10 and blinks 7 and 8 (`CLIENT_860_SEND.md` §5.3); byte tests `wire_860.rs` `party_shields_cover_the_client_range` |
| 810 | Swimming removes conditions; no invisibility or illusions in water | Content | done for 8.60 (`data/versions/860/scripts/movements/other/swimming.lua` on the 8.60 swimming water, catalog 20629-20634: stepping in ends burning, electrified, poison, dazzled, cursed, freezing, drunk and slowed, ends invisibility and illusions and shows the swimmer outfit 267; skulled players are turned back; wiki `Swimming` rev 318404). The protection zone is the map's tile flag |
| 810 | Spear range 6 → 3 | Content | done (860 catalog range 3, Spear rev 298402) |
| 810 | Strike spells hit the current target | Mechanic | done (needTarget instants use the attack target, else the square in front); sim `sim/860/spells/strike_current_target`, `sim/800/spells/strike_current_target` |
| 810 | New spells and runes (frigo, tera, san, mort lines; see wiki file) and rune word changes; removed Poison Storm, Force Strike, Envenom, Ultimate Explosion | Content | done (`data/versions/860/scripts/spells`, `removed.txt`, additive spell formula from 810; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)); sim `sim/860/spells` (strikes, waves, beam, Rage of the Skies, additive heals, removed spells with `sim/772/spells/removed_spells`), `sim/860/runes` |
| 810 | Wands and rods renamed and re-elemented | Content | done (860 catalog; damage, mana, level in `data/versions/860/scripts/weapons`, TibiaWiki as of 8.60); sim `sim/860/weapons`, `sim/800/weapons/rod_moonlight_energy` |
| 810 | Elemental melee weapons (fire sword 24 + 11 fire): second hit of the element, not blocked by shield or armor | Mechanic + Content | done (`weapon_element_damage`; 860 catalog; `sim/860/combat/fire_sword_element`). The look shows "Atk:24" without the element part: no 2010 source gives the 8.60 look text for it |
| 810 | Weapon extra defense ("Def: 20 +1") adds to the defend value | Mechanic + Content | done (`weapon_extra_defense`; 860 catalog) |
| 810 | Equipment protection rebalanced (might ring 20% all, silver amulet earth) | Content | done (860 catalog, from TFS 8.60); sim `sim/860/items/protection_might_ring_silver_amulet` (damage numbers; charges not checked) |

### 8.11 (Apr 2008)

Name rules (website); potion price changes, Ultimate Health and Great Spirit potions; creature rebalance. All content. The 8.60 NPC prices, potions included, are in the NPC trade windows ([NPC_TRADES_860.md](NPC_TRADES_860.md)).

### 8.2 (Jul 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 820 | NPC channel: NPCs talk in a private channel, can serve many players, keywords highlighted | Mechanic + Wire | done (`caps.npc_channel`, `npc/channel.rs`): answers go to the player only as `TALK_FROM_NPC` (5), `TALK_TO_NPC` (4) lines reach only NPCs, `0x9E` ends the conversation silently. Every NPC talks to many players at once with one session per player and is never busy or queued (`GameWorld::npc_policy`, `npc/focus.rs`; TibiaWiki `Updates/8.20` rev 298099). Keyword highlighting is client-side: the 8.60 client draws text between `{` and `}` in #20A0FF (font routine at `0x4b4707`); the server passes NPC text through unchanged. Which words CipSoft braced is NPC content with no 8.60 source for the 7.72 dialogues, so no braces are added; byte tests `wire_860.rs` `speech_modes_and_tails_after_renumbering`, `client_talk_modes_map_back` |
| 820 | NPC trade window (`0x7A`–`0x7C` out, `0x79`–`0x7C` in), classic layout | Wire | done (`npc_shop_classic` from 820: no NPC name, `u8` count, `u32` money (the gold carried: the 8.60 window takes no bank gold, `rules.shop`, `NPC Trade` rev 289772); a fluid's subtype is the server fluid type, which the client keeps and colours only when drawing, `0x4fec60`, and echoes on look, buy and sell); byte tests `wire_860.rs` `npc_trade_classic_layout`, `npc_trade_client_packets` |
| 820 | Island of Destiny: at level 8 the Oracle sends the player there to choose a vocation | Content | Oracle done for 8.60: when the map has an "Island of Destiny" town she sends levels 8-9 to its temple (`The Oracle` rev 317810, `Island of Destiny` rev 299261; the question is the later transcript rev 707701), else she keeps the 7.72 choice. Not done: the vocation NPCs and Captain Kurt (no 2010 or later transcript) and the island's dungeon rules; Raffael is added ([HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md)) |
| 820 | Quests can give experience | Content | engine ready (`player:addExperience`); the 8.2 quests (`Updates/8.20` rev 298099) are not in the 7.72 map; sim `sim/860/scripts/quest_experience` (`addExperience` from a Lua chunk) |
| 820 | Tutorial hints and automap marks sent by server | Wire *(inferred)* | done (`tutorial_and_map_marks` from 820: `0xDC` / `0xDD`, Lua `player:sendTutorial` and `player:addMapMark`); no 8.60 script sends them yet; sim `sim/860/scripts/tutorial_and_map_mark`, `sim/800/scripts/no_tutorial_or_map_mark`; byte tests `wire_860.rs` `tutorial_hint_and_map_mark` |
| 820 | Equipment that raises magic level and shielding; vocation and level limited armor | Mechanic + Content | done (bonuses in the 860 catalog; `equipment_requirements` from 820 refuses armor without the level or vocation, levels and vocations from TibiaWiki as of 8.60) |
| 820 | Cheese stackable | Content | done (8.60 catalog: cheese 3607 `Stackable`); sim `sim/860/items/cheese_stackable`, `sim/800/items/cheese_not_stackable` |

8.21 and 8.22 are content and balance patches.

### 8.3 (Sep 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 830 *(840 per OTClient)* | Login by account name (string) instead of number | Wire | gated (`account_name_login`, `>= 840`); byte tests `wire_860.rs` `login_server_packet_from_the_client`, `game_login_packet_echoes_the_challenge`, `login_server_answer_is_the_classic_character_list` |
| 830 | NPC trade: buy with backpacks, sorting, item weight, greyed-out items | Wire + Mechanic | done (weight in `0x7A`, buy-in-backpacks read: backpacks 2854 at 20 gp each, `rules.shop`, `Updates/8.30` rev 267944; sorting and greying are client-side); byte tests `wire_860.rs` `npc_trade_client_packets` |

### 8.4 (Dec 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 840 | Adler32 checksum on every packet, header offset 8 | Wire | gated (`adler_checksum`, `>= 840`; on for 860); byte tests `wire_860.rs` `adler32_is_the_client_checksum`, `server_frame_has_adler_and_inner_length`, `client_frame_with_random_padding_decrypts` |
| 840 | Capacity sent as u32 (hundredths of oz) | Wire | gated (`stats_capacity_u32`, `>= 840`; on for 860); byte tests `wire_860.rs` `stats_have_u32_capacity_and_stamina` |
| 840 | Talk-type and message-class tables renumbered | Wire | done (`speak_class_table` / `message_class_table`, `talk_modes.rs` out and in); byte tests `wire_860.rs` `speech_modes_and_tails_after_renumbering`, `text_message_classes`, `client_talk_modes_map_back`, `no_core_mode_reaches_the_client_unreadable` |
| 840 | GM-actions packet: 23 reasons | Wire | gated (`gm_actions_len` 23 for 840-849) |
| 840 | Party channel; loot messages to party | Mechanic + Wire | done: Party channel (id 9, 8.60 overlay script; lines reach only the speaker's party; `0xB3` closes it on leaving, `caps.party_channel`). "Loot of a rat: nothing" in green to the corpse owner or their whole party (`loot_message`; in 8.60 it is in the Server Log, wiki `Channels` rev 296717). Full stop after the list: the wiki's examples disagree, none is sent; byte tests `wire_860.rs` `channel_list_and_open` |
| 840 | Shared-exp bonus for creatures over 20 exp | Mechanic | done (`shared_exp.bonus_percent` 5 on creatures worth more than 20, wiki `Updates/8.40` rev 257153; the `Party` page says "20 or more") |
| 840 | Party buff spells (utito/utamo/utori/utura mas sio) | Content | done (`buff_spells`, `spell/buff_840.rs`; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)); sim `sim/860/buffs/train_party`, `party_spells_three` |
| 840 | "Strengthened" icon bit | Wire | done (`icon_strengthened`, `0x1000`; the 8.60 client has the "You are strengthened" tooltip); byte tests `wire_860.rs` `icons_are_u16_with_the_8_4_and_8_5_bits` |
| 840 | Support spells no longer delay weapon attacks | Mechanic | done (`attack_spells_delay_swing`: in group mode only attack spells and runes hold the swing, for their 2 s); sim `sim/860/spells/attack_spell_delays_swing`, `healing_spell_no_swing_delay`, `sim/800/spells/healing_spell_delays_swing` |
| 840 | Health potions no longer cure paralysis | Content | done (potions do not touch paralysis) |
| 840 | Heavy armors knight/paladin-only | Content | done for 8.60: the catalog's `vocations` on the 2010-wiki heavy armors (`REQUIREMENTS_860` in `build_items_860.py`, e.g. Golden Armor rev 294714) enforced by `equipment_requirements` (820) |
| 840 | Exclusive spell pairs: Protector / Blood Rage, Swift Foot / Sharpshooter; Charge | Content + Mechanic | done (one buff slot per pair). The NPC switch is not modelled: `Protector` rev 264550, `Swift Foot` rev 277916 and `Sharpshooter` rev 298512 say a learnt pair "can easily be switched at an NPC for 500 gp" (`Blood Rage` rev 263001: "a small fee") but name no NPC or keyword, and Zoltan's page (rev 317995) lists no switch; sim `sim/860/buffs/blood_rage_protector`, `sharpshooter_swift_foot`, `charge`, `buffs_survive_relog`, `sim/800/buffs/buff_spells_absent` |
| 840 | Wild Growth becomes a rune; Holy Missile rune | Content | done (overlay runes; the instant is in `removed.txt`); sim `sim/860/runes/wild_growth`, `holy_missile` |
| 840 | Rookgaard and Island of Destiny bank capped at 1,000 gold | Content | done: `rules.bank.juniorLimit` 1000 for characters without a vocation; junior accounts neither send nor receive transfers ([BANK_860.md](BANK_860.md)); Paulie (Rookgaard) and Raffael (Island of Destiny) added. The 1,000 gold carried to the mainland is Captain Kurt's rule (`Captain Kurt` rev 319685), not the Oracle's: not enforced, Kurt has no 2010 dialogue |

### 8.41 (Mar 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 841 | Login challenge (`0x1F` timestamp and random; client echoes it) | Wire | gated (`prelogin_challenge`, `>= 841`); byte tests `wire_860.rs` `challenge_frame_is_plain_with_adler`, `game_login_packet_echoes_the_challenge` |
| 841 | `0x6A` add-thing carries a stack-position byte | Wire | done (`add_thing_stackpos`); byte tests `wire_860.rs` `add_creature_unknown_and_known_with_stackpos`, `tile_item_add_update_remove_and_move` |
| 841 | Message size check | Wire | done (inner `u16` length after the adler32, `initial_buffer_position` 8); byte tests `wire_860.rs` `server_frame_has_adler_and_inner_length`, `server_frames_fit_the_client_receive_buffer` |
| 841 | Death penalty curve: 10% to level 24, then falls by level; skills use the same percent | Mechanic | done (`death_penalty_model` curve from 841; `Death` rev 315355, `Updates/8.41` rev 231312). Simulations `sim/860/death/penalty_curve_level_50` (experience, magic level and fishing), `penalty_curve_level_100`, `penalty_low_level`; the older flat rule (`Death` rev 131017, `Blessings` rev 123502) in `sim/800/death/flat_penalty` and the 7.72 `no_bag_no_dialog_772` |
| 841 | Blessings 8% each (was 10%); item loss by blessing count 30/55/75/90/100%; price by level | Mechanic | done for the loss: `death_loss_fraction_841` (×0.7 promoted, ×0.92 per blessing) and `item_loss_permille_841` (containers 100/70/45/25/10/0%, items a tenth; `Death` rev 315355, `Blessings` rev 317823). Price by level done: Norf, Edala, Humphrey, Eremo and Pydar in `data/versions/860/npc/scripts` (written by `tools/npc-blessings-860/build_blessings_860.py`) charge 2,000 to level 30, 200 × (level − 20) to 119, 20,000 from 120, 10% off the spark with a phoenix egg (`Blessings` rev 317823, NPC pages rev 318113/317946/303374/317819/318157). Henricus added: all five blessings for 5.5 times one (`Blessing of the Inquisition` rev 270860), offered once quest value 8200 (the Inquisition Quest, not in the data) is set. Not done: the Pilgrimage of Ashes 50% (the quest is not in the data). Twist of Fate has no page before 2010-08-23, so it is not 8.60. Simulations `sim/860/death/blessings_exp_loss` (×0.92 per blessing, ×0.7 promoted), `item_loss_by_blessings` (fixed seed), `amulet_of_loss_blessings`, `red_skull_full_loss`, `hardcore_victim_loss`; 8.0 (blessings do not lower item loss) `sim/800/death/item_loss`, `amulet_of_loss` |
| 841 | Stamina 42 h; regen 1 per 3 min after 10 min offline, top hour 1 per 12 min; +50% exp in hour 42 for premium | Mechanic | done (`StaminaRules::for_version`, `stamina.rs` `offline_regen`, `death.rs` `stamina_share`); regen only offline, checked: wiki `Stamina` rev 321565 "To regenerate stamina, you must be logged off". Spent only on creature kills that give experience, at least 2 minutes per kill (`stamina_rules.kill_minutes`, `stamina.rs` `spend_on_kill`; rev 321565 "only drained when you are gaining experience after killing a monster ... minimum ... two minutes"); the wiki gives no pace for a running hunt, so a kill within a minute after the paid time costs 1 minute (TFS) |
| 841 | 2 s attack delay after floor change, teleport, travel, levitate, house kick | Mechanic | done (`pvp_rules.move_attack_delay_ms` 2000, `Updates/8.41` rev 231312): any floor change or move of more than one square; aggressive spells and runes get "You are exhausted"; sim `sim/860/pvp/attack_delay_floor_change` (stairs), `attack_delay_teleport`, negative `sim/800/pvp/no_attack_delay_floor_change` |
| 841 | True invisibility: invisible creatures are not sent | Wire + Mechanic | done (`monster_invis_removes_from_tile` gated `>= 841`, `Updates/8.41` rev 231312: "Invisible creatures will really be invisible for bots"; the OT 8.0 source did it earlier, CipSoft's 8.0 did not, so 8.0 now keeps the 7.72 looktype-0 outfit change). Sims `sim/860/pvp/true_invisibility`, `sim/800/pvp/no_true_invisibility` |

### 8.42

Client sends hardware and OS info (privacy policy). Optional to parse.

### 8.5 (Jul 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 850 | Black skull at 2× red frags, 45 days; restrictions; 100% PvP damage taken; respawn 40 HP / 0 mana | Mechanic + Wire | done (`pvp_rules.black_skull_days` 45, `Skull System` rev 297293): the ban verdict gives a black skull instead; no attacks on unmarked players, no area spells or runes, no burst arrows (the 8.60 `burst_arrow.lua` checks `SKULL_BLACK`; the arrow flies and is spent but bursts on no one, the wiki gives no message), no summons or convince; full PvP damage taken; saved as skull 5; 40 HP / 0 mana respawn (`lifecycle.rs` `prepare_player_death_save`), everything worn lost with the amulet of loss and the blessings (`Death` rev 315355): simulations `sim/860/death/black_skull_respawn`, `sim/860/pvp/black_skull_full_damage` (100 fire damage: 100 on the black skull, 50 on an unmarked player); byte tests `wire_860.rs` `creature_update_packets` |
| 850 | Kill credit: last 20 damage dealers within 60 s | Mechanic | done for frags (`pvp_rules.kill_credit_all_damage_dealers`, `Updates/8.50` rev 320162): every player in the damage map within 60 s gets the unjust frag. The 20-name death list is website data and is not stored (the DB keeps two killers) |
| 850 | Self-defence without PZ lock (normal PvP); attacking red/black gives yellow | Mechanic | done (`pvp_rules.self_defence_without_pz_block`, `pvp_rules.rs` `attack_blocks_pz`); the yellow skull already held in 7.72 `record_attack` |
| 850 | No PZ lock for attacking party members | Mechanic | done (`attack_blocks_pz`) |
| 850 | PZ-block and in-PZ icon bits | Wire | done (`caps.pz_icons` 850: bit 13 PZ block, bit 14 in PZ; the client reads both at `0x45d7f0`/`0x45d800`, names from OTClient); byte tests `wire_860.rs` `icons_are_u16_with_the_8_4_and_8_5_bits` |
| 850 | Server Log channel: system messages split from Default | Wire + Mechanic | done by the client: "Server Log" is one of the 8.60 client's own tabs (with Default, NPCs, Rule Violations) and it routes `0xB4` by message class; the server only sends the 8.40 message classes |
| 850 | GM-actions packet: 20 reasons (client-confirmed for 860) | Wire | done (`gm_actions_len` 20 from 850); byte tests `wire_860.rs` `self_appear_and_gamemaster_actions` |
| 850 | Marriage, elemental amulets with charges, lighter spellbooks, protected house yards | Content | amulets done (8.60 catalog: 200 charges, Magma Amulet rev 235594); spellbook done (18.00 oz, Spellbook rev 312710); house yards done (`house_items_need_invite` from 850: an uninvited player cannot put items on house tiles, 7.72's NOTINVITED; `Updates/8.50` rev 320162). Marriage done at Lynda and Brewster ([HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md), `Marriage` rev 308874): wedding ring and outfit box from each partner, engraved rings, the bond in storage 8500, divorce for 5,000 gold breaks both rings. Not done: Llathriel, Ferus and Lugri (no 2010 dialogue), the Newly Wed outfits (the outfit list has no 8.x outfits), Meluna |

8.51 and 8.52 are client fixes.

### 8.53 (Nov 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 853 | World types renamed: Optional / Open / Hardcore PvP | Mechanic | done (`worldType` also takes `optional-pvp`, `open-pvp`, `hardcore-pvp`) |
| 853 | War system (declared on website): justified war kills, PZ lock, guild-channel announcements | Mechanic | not done: wars are declared on the website (`War System` rev 318799) and the DB has no war tables; adding them would be an OT-custom system |
| 853 *(854 per OTClient)* | War emblems on creatures | Wire | done (`creature_emblem_and_unpassable`, 854); byte tests `wire_860.rs` `add_creature_unknown_and_known_with_stackpos`, `login_map_carries_the_player_as_0x61` |
| 853 | Optional PvP: no blocking (walk through after a 1 s bump), war-only paralyze, war-scoped walls | Mechanic | done for walking (`pvp_rules.optional_pvp_walk_through_ms` 1000: tibia.com news 1107 says a second step within 1 s passes; `Stacking` rev 278999 says 2 steps within 5 s, the news wins; not on quest or level doors nor on a square next to a depot locker (news 1107; the 2010 wiki pages are silent), at most 9 characters); the unpassable byte is 0 for passable characters. Paralyze and walls stay off without wars |
| 853 | Stacking: top character takes clicked attacks; deeper characters cannot attack, cast area, loot or heal | Mechanic | done for spells, runes, heals of others and opening corpses ("too crowded"; `Stacking` rev 278999). Weapon attacks are not blocked: that page says deeper characters may still use weapons. Magic wall and wild growth on Optional PvP use the 8.60 passable items 10181/10182 |
| 853 | Snap-back on bumping | Mechanic | done (the first step into characters is refused); sim `sim/860/pvp/snap_back_open_pvp` |
| 853 | Hardcore PvP: blessings allowed, no exp from player kills | Mechanic | done (`pvp_rules.hardcore_pvp_rules`, `Hardcore PvP` rev 286592: no PvP experience, NPCs sell blessings and AoL; tested on Norf) |
| 853 | Rookgaard can only be left at level 8–9 | Content | done for 8.60: the Oracle greets only levels 8 and 9 (The Oracle rev 317810, Rookgaard rev 314961); below 8 her 7.72 answer; no answer to level 10+ is recorded in 2010, so she stays silent |

### 8.54 (Dec 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 854 | Creature packet: guild emblem byte (new creatures) and "unpassable" byte (always); `0x92` updates unpassable | Wire | done (`creature_emblem_and_unpassable`); byte tests `wire_860.rs` `add_creature_unknown_and_known_with_stackpos`, `login_map_carries_the_player_as_0x61`, `creature_update_packets` |
| 854 | Snap-back only when stacking is possible | Mechanic | done (`Updates/8.54` rev 285841): the unpassable byte tells the client which characters it may step into |
| 854 | Creature products (light stackable loot) | Content | done for the 7.72 creatures' loot (`data/versions/860/monster`, 2010 loot lists); auto-stacking of skinned products: sim `sim/860/autostack/skinned_product` |

### 8.55 (Mar 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 855 | No loot when top damage dealer has 14 h stamina or less | Mechanic | done (`stamina_rules.no_loot_minutes`, `death_defer.rs` `stamina_destroys_loot`) |
| 855 | Happy hours: +50% for the first 2 h (down to hour 40); regen 1 per 10 min | Mechanic | done (`stamina_rules.happy_*`, `data/formulas/860.lua` `experience.stamina.happyHour`) |
| 855 | In-game name report dialog | Wire *(inferred)* | done (`caps.name_reports`, `0xF2` type 0, `rule_violation.rs` `player_report_860`): logged, answered with server `0xF2`; the report is not held back by the action lockout (`receiving/gate.rs`; the simulation found every report dropped). The 2-pending / 4-in-30-days limits need a customer-support system and are not kept; byte tests `wire_860.rs` `report_answer`, `player_reports_parse` |
| 855 | Faster kick after banishment | Mechanic | nothing to do: "The automatic bot detection tool is improved, players who receive a banishment will be kicked faster from the game than the next server save" (`Updates/8.55` rev 305973, news 1263). It concerns CipSoft's automatic bot detection, which this server does not have; the only banishment it gives (excessive unjust kills, `skulls.rs`) kicks at once in every version |

### 8.56 / 8.57 (May 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 856 | Statement and bot reports in game | Wire + Mechanic | done (`caps.statement_reports`): every listener of a public-channel line gets its statement id; a statement report needs a statement the reporter heard, said by the named player; byte tests `wire_860.rs` `player_reports_parse` |
| 857 | NPCs and creatures cannot be reported | Mechanic | done (a name of an NPC or creature race, with no such player online, is refused; NPCs in the world count too, so script NPCs without a declarative definition are refused) |

### 8.6 (Jun 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 860 | Attack and follow carry a u32 sequence; `0xA3` cancel-target echoes it | Wire | done (`attack_sequence`); `0xA3` echoes the last sequence the client sent with `0xA1` / `0xA2` (`sessions.attack_sequence`), and the client clears its target only for 0 or its current counter (0x4122d0), so a cancel never clears a newer pick; byte tests `wire_860.rs` `attack_sequence_and_cancel`; sim `sim/860/combat/cancel_echoes_attack_sequence`, `sim/800/combat/cancel_target_one_byte` |
| 860 | Runes and potions stackable (rune count is the stack count; weight per rune) | Content + Mechanic | done for runes (8.60 catalog flags them `Stackable`, as the 8.60 dat does); potions are in the catalog and stack too; fixed: the 8.60 rune weights (they were all 1.20 oz; `RUNE_WEIGHTS_860` in `build_items_860.py`, `Updates/8.60` rev 320953) and the carried weight after a rune is used; sim `sim/860/runes/stack_weight`, `sim/800/runes/rune_charges_800` |
| 860 | Auto-stacking into existing stacks (potions, runes, food, NPC money, products) | Mechanic | done (`container_autostack_any_slot` from 860); fixed: a partial stack moved into a container and NPC change, food and skinned products (`create_at_creature.rs`) did not auto-stack; sim `sim/860/autostack/{pickup_any_slot,npc_money_and_food,skinned_product}`, negatives `sim/800/autostack/*` |
| 860 | No loot bags: loot lies loose in the corpse | Content | done (`corpse_loot_loose`: the spawn bag is emptied into the corpse) |
| 860 | Key ring removed (Jewelled Backpack) | Content | done: catalog row 5801 is the jewelled backpack (17.00 oz, 22 slots, backpack slot; Key Ring rev 306130, Jewelled Backpack rev 314404; `FIXES_860`) |
| 860 | Achievements | Website | out of scope: shown only on the character page and highscores of the website (Updates/8.60 rev 320953); the 8.60 client has no achievement window or text |
| 860 | Unified spell text (only canonical words shown) | Mechanic | done (`unified_spell_text`); sim `sim/{860,800}/spells/spell_text` |
| 860 | Field runes on Optional PvP last as long as on Open PvP | Mechanic | done (`Updates/8.60` rev 320953: the 8.60 catalog's PvP fields 2131-2135 get their durations, `FIXES_860`) |
| 860 | Statement reports from more channels | Mechanic | done (`caps.statement_reports_everywhere`: party, guild, private chat, default channel, private messages; wiki `Updates/8.60` rev 320953) |
| 860 | Captains can kick blockers | Content | not done: `Updates/8.60` rev 320953 names the feature but not the captains, the keyword or where blockers go |
| 860 | Bank pays out only with enough capacity | Content | done: `BankRules::withdraw_needs_capacity`, on from 8.60 ([BANK_860.md](BANK_860.md)) |

The 8.60 client has the Rule Violations channel (Ctrl+R; client `0x9B`–`0x9D`, server `0xAE`–`0xB1`). The TFS 1.8
downgrade does not implement it, so it comes from the 7.72 code TFS-RUST already has: done
(`rule_request_772.rs`, checked byte for byte against the client in its 8.60 tests). The request, answer and
player-answer talk modes go out and come in as 9, 10 and 11. From 8.60 the reporter may cancel their own
request (`0x9D`); 7.72 lets only a gamemaster do that. The client settles it: it sends `0x9D` when the tab is
closed, and its help text says "your message will disappear if you close this channel and that the gamemaster
will not be able to process your report". Closing the NPC tab (`0x9E`) gets no answer: the client has no
handler for a server `0x9E`, and an NPC line would open the tab again.

## Implementation status

The first shard pass wires protocol 860 end to end. `clientVersion = 860` (or
`TFS_PROTOCOL_VERSION=860`) selects it.

- **Protocol.** `ProtocolVersion::V860`, `ProtocolCaps` gated `>= NNN`, `Codec860`
  (8.00 codec plus the 8.60 differences), adler32 frames up to 16392 bytes, the `0x1F`
  challenge, RSA at 9 / 21, talk types and message classes renumbered on the way out
  (`talk_modes.rs`) and back in `0x96`.
- **Client packets.** Attack and follow read the trailing sequence, shared exp reads a
  `u32`, outfits read addons, auto-walk and say follow the 8.60 layouts.
- **Server packets.** `0x0B` with 20 bytes, `0xA0` capacity `u32`, `0x6A` stackpos,
  emblem and unpassable bytes on creatures, `0xA3` sequence, outfit window with 1-25
  outfits, shop `0x7A` without the NPC name and `0x7B` with `u32` money, quest log and
  death dialog. `0x0F` and `0x9E` are never sent.
- **Mechanics.** `MechanicsProfile` 860 arm and `data/formulas/860.lua`: 8.0 weapon damage,
  8.1 additive spell and heal formulas, separate attack and healing exhaust, 8.1 elemental weapons and weapon extra defense, 8.41 death curve and 42 h stamina, 8.41 and 8.55 stamina rules, 8.6 auto-stacking, linear speed.
  8.0 weapon level penalty, one shield, thrown weapons coming back; 8.1 freezing, dazzled
  and cursed; 8.2 level and vocation limited armor.
- **Spells, runes, potions.** The 8.0-8.60 spells and runes and the 8.1 potions in the
  `data/versions/860/scripts` overlay. See [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md).
- **Creatures.** `data/versions/860/monster`: 146 of the 7.72 creatures with their 8.60
  hit points, experience, element modifiers and immunities, loot, flags and the attacks
  the wiki shows changed after 7.72 (8.11 hydra and giant spider spells), from TibiaWiki
  as of 8.60. Loot lies loose in the corpse; skinning and dusting; the 7.9 slime. See
  [MONSTERS_860.md](MONSTERS_860.md).
- **Items.** `data/versions/860/item_changes.ron`: the 8.0 catalog sent under real 8.60 client ids,
  with runes stackable, plus 4969 8.1-8.60 items from the TFS 8.60 datapack. See
  [ITEM_IDS_860.md](ITEM_IDS_860.md).

- **NPC channel.** `caps.npc_channel` (820): dialogue answers go to their player only as
  `TALK_FROM_NPC`; the NPC tab's `TALK_TO_NPC` lines reach only NPCs; `0x9E` drops the player.
  NPCs keep one conversation per player and serve many players at once.
- **Rule Violations.** The 7.72 request queue on the 8.60 talk modes (`0xAE`-`0xB1` out,
  `0x9B`-`0x9D` in).
- **Stamina.** `StaminaRules`: 8.41 offline regen steps and premium hour, 8.55 two-hour band
  and no loot at 14 h; spent only on creature kills, 2 minutes at least.
- **Saved conditions.** The 8.4 buff spells and 8.0 skill potions are saved with the other
  conditions in `players.conditions` (own attribute 200 in the blob, `condition_blob.rs`).
  Poison, fire, energy and the 8.1 freezing, dazzled and cursed keep their exact timer
  (attribute 202, every version): 7.72 saves every skill timer with the character
  (`TPlayer::SaveData`, `crplayer.c:1249`, `TSkill::Save` with `Cycle`, `Count`, `MaxCount`
  and `FactorPercent`) and arms it again at login (`TSkill::Load`, `crskill.c:382-399`).
  Before, a poison was dropped (its `Cycle` is the damage pool) and fire and energy came
  back as a timer counted in seconds. The damage origin is not saved, as in 7.72.

- **Shrines and swimming (8.1).** Gem enchanting at the holy shrines and the enchanted
  weapons, and the swimming water, as overlay scripts keyed on their 8.60 item ids, so they
  work on a newer map that has them. Using a stack of gems on a shrine charges one gem (the
  wiki gives the cost of one). An enchanted weapon whose charges run out turns back into the
  plain weapon (its catalog `decay_to`). Lua has `player:getSoul()` and `player:addSoul()`.
  The movements loader now reads the version overlays.

- **NPC trades.** 159 NPCs open the 8.60 trade window on `trade` with their 8.60 goods and
  prices ([NPC_TRADES_860.md](NPC_TRADES_860.md)).

Not done yet: the Island of Destiny's vocation NPCs,
Captain Kurt and the other wedding priests (no 2010 dialogue), the Newly Wed outfits (no 8.x
outfit list), the captains'
kick, switching the 8.4 spell pairs at an NPC (the 2010 wiki names no NPC or keyword), the creature attacks the wiki gives no 8.60
numbers for (speed, armor, the demon's 8.11 haste and paralyze;
[MONSTERS_860.md](MONSTERS_860.md)), and every row above still marked **check**.
Party, channels and reports: report limits and
customer-support handling need a website system; the `0xF2` answer texts are the shard's own.
Simulations (`crates/tfs-rust-parity/sim/860/{party,chat,stamina,pvp}`) cover this area; not
simulated: the world type names in `config.lua` (a config parse, unit-tested).
PvP: the Pilgrimage of Ashes blessing discount and the Inquisition Quest that unlocks Henricus'
blessing (quests not in the data), guild wars (declared on the website; no war tables). Creatures that cause
freezing, dazzled or cursed: no 7.72 creature does in 8.60 (2010 wiki), and the data has no 8.x
creatures. Combat simulations: the three conditions only from a Lua chunk (nothing in the data applies them),
the changed creature attacks (vampire life drain, hydra ice: a hit's element and range cannot be
told apart in the lab) or the black-skull burst arrow (no scenario line gives a black skull); the
look of an elemental weapon has no element part (no 2010 source for the text).
8.0 server: these 8.0 values have no pre-8.1 source (2010 used): the new spells' damage formulas,
Mastermind's 10 minutes, the potion texts, and the levels of 24 weapons with no 2007 page.
Not done yet: an 8.0 melee / distance damage simulation (no source for the ranges), checks
on the charges of non-stackable objects (might ring, 8.0 runes: the simulator counts objects).

## Wire summary for `ProtocolCaps` 860

Checked against the real 8.60 client ([CLIENT_860_RECV.md](CLIENT_860_RECV.md),
[CLIENT_860_SEND.md](CLIENT_860_SEND.md)). Full list in [WIRE_860.md](WIRE_860.md),
*Proposed ProtocolCaps for 860*.

- Existing fields that turn on: `adler_checksum`, `prelogin_challenge`,
  `account_name_login`, `outfit_addons`, `stats_capacity_u32`, `icons_u16`.
  `initial_buffer_position` 8, `xtea_length_slack` 6,
  `self_appear_opcode` `0x0A`.
- Existing fields that stay off: `move_creature_self_packet` (it switches the whole
  TFS movement and tile-order model, not just the self `0x6D`; 8.60 is a CipSoft client
  like 8.0, so it keeps the 8.0 setting), `session_key_login`, `item_mark_byte`,
  `item_animation_byte`, `creature_type_byte`, `outfit_mount`, `speed_halved`,
  `stats_u64_experience`, `skills_u16`.
- New fields: `add_thing_stackpos` (841), `creature_emblem_and_unpassable` (854),
  `attack_sequence` (860), `speak_class_table` and `message_class_table` (840),
  `max_coalesced_payload` (outer length ≤ 16392), `npc_shop_classic` (820), `tutorial_and_map_marks` (820), `icon_strengthened` (840), RSA
  offsets (game 9, login 21), `max_magic_effect` 70 / `max_missile` 42,
  `gm_actions_len` 20, `rule_violation_report_860`, `rule_violation_channel`,
  `quest_log` (790), `death_dialog` (790), `container_item_limit`,
  `party_shared_exp_shields` (810), `party_channel` (840), `name_reports` (855),
  `statement_reports` (856), `statement_reports_everywhere` (860).

Things that disconnect the real client: talk types 4, 16 or 18 in `0xAA`; message
classes above 29 in `0xB4`; opcodes `0x0F` and `0x9E` from the server; an outfit
window with 0 or more than 25 outfits; a `0x0B` that is not 20 bytes.

The shipped client has the CipSoft RSA key, so it needs an IP and RSA changer.

## Open questions

Details in the ambiguity list of
[TIBIAWIKI_UPDATES_780_860.md](TIBIAWIKI_UPDATES_780_860.md#ambiguities).

1. Account-name login: 8.30 (wiki) or 8.40 (OTClient)?
2. War emblem byte: 8.53 (wiki) or 8.54 (OTClient)?
3. Settled: monster invisibility follows the wiki, 8.41 (rev 231312); the 780 gate came from
   the OT 8.0 source, not CipSoft's 8.0.
4. Which talk-type and message-class table 8.0 to 8.31 used (OTClient folds them together).
5. Settled: the wiki as of 8.60 (Updates/8.00 rev 167633) lists the level requirements but no
   penalty; "reduced by half" was added in 2019 (rev 780207). The 50% comes from TFS 8.60
   (`weapon_under_level_percent`).
6. Shared-exp split in 8.60: settled as an equal split rounded up (wiki 8.1) plus the 5%
   8.4 bonus. The source's per-vocation bonus table is modern.
7. Not settled by the client: `0xB4` text colours, the `0xA0` fight, chase and
   secure values, the longest auto-walk path, and the container item limit.

Settled by the client: both report packets exist (`0xE7` GM banishment with the 7.72
layout, `0xF2` player report with the new layout), and server `0xF2` `str text` answers a
player report (the client waits 600 s for it before the next report).
