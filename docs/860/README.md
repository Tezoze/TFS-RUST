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
| 780 | Outfit addons byte in outfit; new outfit window protocol | Wire | gated (`outfit_addons`, `>= 780`) |
| 780 | Player icons are u16 | Wire | gated (`icons_u16`, `>= 780`) |
| 780 | Stamina in the stats packet | Wire | done (`Codec800` `0xA0` sends `u16` minutes; `Codec860` keeps it) |
| 780 | Speaker level in talk packets (`GameMessageLevel`) | Wire | done (`Codec800` `0xAA` sends `u16` level; `Codec860` keeps it) |
| 780 | New fluid colour ids (`GameNewFluids`) | Wire | done (`liquid_color_800` in `Codec800`, used by 860 and the 860 shop) |
| 780 | Hotkeys hold objects; use on self / target / crosshair | Wire | gated (`hotkey_object_use`) |
| 780 | Runes aimed at creatures from the battle list | Wire | gated (`hotkey_object_use`) |
| 780 | Stamina: 56 h pool, half exp in last 14 h, none at 0, offline regen 1 min per 2 min | Mechanic | done (`stamina_max_minutes` gated `>= 780`); 8.0 file says regen per 180 s. The half experience in the last 14 h is not modelled |
| 780 | Loot protection: 10 s for top damage dealer or their party | Mechanic | check |
| 780 | Spawn blocking only counts the same floor | Mechanic | check |
| 780 | Skinning and dusting (Obsidian Knife, Blessed Wooden Stake) | Content | check |
| 780 | Busy boat captains still serve "bring me to" (premium) | Content | check |

### 7.81 / 7.82

Account deletion and recovery-key rules (website), the Linux client. Nothing for the server.

### 7.9 (Dec 2006)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 790 | Writable items carry the last-written date | Wire | gated (`container/ui.rs`, `>= 790`) |
| 790 | Quest log window (`0xF0` / `0xF1`) | Wire | done (`caps.quest_log`) |
| 790 | Quest-line advance message on storage change | Mechanic | gated (`npc/host.rs`, `< 790`) |
| 790 | "You are dead" dialog (`0x28`) | Wire | done (`caps.death_dialog`) |
| 790 | Empty bag in an empty backpack slot after death | Mechanic | gated (`lifecycle.rs`, `< 790`) |
| 790 | Outfit window shows the outfit name | Wire | done (`send_outfit_window_860` sends names) |
| 790 | Bank: deposit, withdraw, transfer; rent and bids paid from the bank | Mechanic | shared (bank code exists) |
| 790 | House furniture is player-placed; window shutters | Content | check |
| 790 | Slime poison weaker, cannot kill | Content | check |
| 790 | Rookgaard trade channel (no-vocation only) | Mechanic | check |
| 790 | Healers heal while busy | Content | check |

### 7.92

Anniversary items and raids only (content).

### 8.0 (Jun 2007)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 800 | Weapon damage driven by skill, small level bonus | Mechanic | gated (`attack_tuning`, `== 800`) |
| 800 | Spell damage driven by magic level | Mechanic | gated (`spell_coeff`, `== 800`) |
| 800 | Healing unchanged in 8.0 | Mechanic | gated (`heal_coeff` keeps 7.72 scale) |
| 800 | Berserk: flat mana, scales with weapon and skill | Mechanic | gated (`berserk`, `== 800`) |
| 800 | Weapon and ammo level requirements (damage penalty below) | Mechanic | done (`weapon_under_level_percent` 50 from 800: below the weapon's or ammo's level the attack is halved instead of refused; levels in the 860 catalog from TibiaWiki as of 8.60. The 2010 wiki gives no figure, so 50% is from TFS 8.60) |
| 800 | Two-handed weapons knight-only (except staves and polearms) | Content | done (vocations in the 860 catalog, `REQUIREMENTS_860` in `build_items_860.py`, TibiaWiki as of 8.60) |
| 800 | Weapon extra-defense modifier | Mechanic | done (`weapon_extra_defense` now from 800, news 536; the 8.0 catalog has no extra-defense values, so only 8.60 data uses it) |
| 800 | No two shields at once | Mechanic | done (`one_shield_only` from 800) |
| 800 | Thrown spears and ammo stay in hand | Mechanic | done (`thrown_weapons_stay` from 800: a thrown weapon that does not break comes back; Spear rev 298402) |
| 800 | Arrow and bolt damage uses distance skill (incl. Burst Arrow) | Mechanic | done (missiles already use distance; 8.60 Burst Arrow in `data/versions/860/scripts/weapons/burst_arrow.lua`, rev 301254) |
| 800 | Find Person costs mana when target offline; Heal Friend needs line of sight | Content | check |
| 800 | New spells: exori hur, exori mas, exori gran, exori con, exeta con, exevo con hur, exevo con grav | Content | done for 8.60 (overlay); 8.0 itself unchanged |
| 800 | Skill and magic-level potions (Ice Islands quest flasks) | Content | check |

`formulas.rs` keys 8.0 tuning on `== 800`. For 8.60, decide each field separately:
most of these carried on, but heals changed in 8.1, and stamina changed in 8.41 and 8.55.

### 8.1 (Dec 2007)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 810 | Element system: earth (poison deals direct damage), ice, holy, death | Mechanic | shared (`CombatType` has them); ice, holy and death now have Lua combat types, hit effects and text colours |
| 810 | Creature element immunities, weaknesses, resistances; equipment absorb | Mechanic + Content | done (`monster_element_modifiers`; `elements` and ice / holy / death immunities in `data/versions/860/monster`, TibiaWiki as of 8.60; see [MONSTERS_860.md](MONSTERS_860.md)) |
| 810 | Conditions dazzled, freezing, cursed (+ icon bits) | Mechanic + Wire | done (`elemental_conditions` from 810: ice, holy and death damage over time, Lua `CONDITION_FREEZING` / `DAZZLED` / `CURSED`; icon bits 9 / 10 / 11 checked in the client). No 8.60 creature applies them yet |
| 810 | Healing and attack spells on separate exhaust | Mechanic | done (`spell_groups` from 810; attack 2 s, healing and support 1 s; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)) |
| 810 | Healing needs magic level (heal formula moves to `level/5 + ml*x + y`) | Mechanic | done (`heal_coeff` additive from 810; `860.lua`) |
| 810 | Potions replace life and mana fluids (level and vocation limits) | Content + Mechanic | done (`data/versions/860/scripts/actions/other/potions.lua`; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)) |
| 810 | Enchanting gems and weapons at shrines | Content | check |
| 810 | Party shared experience: 2/3 level rule, 30 sqm of leader, ±1 floor, 2 min activity, equal split rounded up, stamina-reduced share, soul only if share ≥ level | Mechanic | shared (1098 party code; split rules need an era check) |
| 810 | Party shields show shared-exp states | Wire | check |
| 810 | Swimming removes conditions; no invisibility or illusions in water | Content | check |
| 810 | Spear range 6 → 3 | Content | done (860 catalog range 3, Spear rev 298402) |
| 810 | Strike spells hit the current target | Mechanic | done (needTarget instants use the attack target, else the square in front) |
| 810 | New spells and runes (frigo, tera, san, mort lines; see wiki file) and rune word changes; removed Poison Storm, Force Strike, Envenom, Ultimate Explosion | Content | done (`data/versions/860/scripts/spells`, `removed.txt`, additive spell formula from 810; see [SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)) |
| 810 | Wands and rods renamed and re-elemented | Content | done (860 catalog; damage, mana, level in `data/versions/860/scripts/weapons`, TibiaWiki as of 8.60) |
| 810 | Elemental melee weapons (fire sword 24 + 11 fire): second hit of the element, not blocked by shield or armor | Mechanic + Content | done (`weapon_element_damage`; 860 catalog) |
| 810 | Weapon extra defense ("Def: 20 +1") adds to the defend value | Mechanic + Content | done (`weapon_extra_defense`; 860 catalog) |
| 810 | Equipment protection rebalanced (might ring 20% all, silver amulet earth) | Content | done (860 catalog, from TFS 8.60) |

### 8.11 (Apr 2008)

Name rules (website); potion price changes, Ultimate Health and Great Spirit potions; creature rebalance. All content. The 8.60 NPC prices, potions included, are in the NPC trade windows ([NPC_TRADES_860.md](NPC_TRADES_860.md)).

### 8.2 (Jul 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 820 | NPC channel: NPCs talk in a private channel, can serve many players, keywords highlighted | Mechanic + Wire | done for the channel (`caps.npc_channel`, `npc/channel.rs`): answers go to the player only as `TALK_FROM_NPC` (5), `TALK_TO_NPC` (4) lines reach only NPCs, `0x9E` ends the conversation silently. Serving many players at once and `{keyword}` highlighting (NPC content) are not done |
| 820 | NPC trade window (`0x7A`–`0x7C` out, `0x79`–`0x7C` in), classic layout | Wire | done (`npc_shop_classic` from 820: no NPC name, `u8` count, `u32` money) |
| 820 | Quests can give experience | Content | check |
| 820 | Tutorial hints and automap marks sent by server | Wire *(inferred)* | done (`tutorial_and_map_marks` from 820: `0xDC` / `0xDD`, Lua `player:sendTutorial` and `player:addMapMark`); no 8.60 script sends them yet |
| 820 | Equipment that raises magic level and shielding; vocation and level limited armor | Mechanic + Content | done (bonuses in the 860 catalog; `equipment_requirements` from 820 refuses armor without the level or vocation, levels and vocations from TibiaWiki as of 8.60) |
| 820 | Cheese stackable | Content | check |

8.21 and 8.22 are content and balance patches.

### 8.3 (Sep 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 830 *(840 per OTClient)* | Login by account name (string) instead of number | Wire | gated (`account_name_login`, `>= 840`) |
| 830 | NPC trade: buy with backpacks, sorting, item weight, greyed-out items | Wire + Mechanic | done (weight in `0x7A`, buy-in-backpacks read; sorting and greying are client-side) |

### 8.4 (Dec 2008)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 840 | Adler32 checksum on every packet, header offset 8 | Wire | gated (`adler_checksum`, `>= 840`) |
| 840 | Capacity sent as u32 (hundredths of oz) | Wire | gated (`stats_capacity_u32`, `>= 840`) |
| 840 | Talk-type and message-class tables renumbered | Wire | done (`speak_class_table` / `message_class_table`, `talk_modes.rs` out and in) |
| 840 | GM-actions packet: 23 reasons | Wire | gated (`gm_actions_len` 23 for 840-849) |
| 840 | Party channel; loot messages to party | Mechanic + Wire | check |
| 840 | Shared-exp bonus for creatures over 20 exp | Mechanic | check |
| 840 | Party buff spells (utito/utamo/utori/utura mas sio) | Content | missing (needs skill-buff conditions) |
| 840 | "Strengthened" icon bit | Wire | done (`icon_strengthened`, bit 12 checked in the client; skill rings and skill-raising conditions) |
| 840 | Support spells no longer delay weapon attacks | Mechanic | check |
| 840 | Health potions no longer cure paralysis | Content | done (potions do not touch paralysis) |
| 840 | Heavy armors knight/paladin-only | Content | check |
| 840 | Exclusive spell pairs: Protector / Blood Rage, Swift Foot / Sharpshooter; Charge | Content + Mechanic | Charge done; the pairs are missing (need skill-buff conditions) |
| 840 | Wild Growth becomes a rune; Holy Missile rune | Content | done (overlay runes; the instant is in `removed.txt`) |
| 840 | Rookgaard and Island of Destiny bank capped at 1,000 gold | Content | check |

### 8.41 (Mar 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 841 | Login challenge (`0x1F` timestamp and random; client echoes it) | Wire | gated (`prelogin_challenge`, `>= 841`) |
| 841 | `0x6A` add-thing carries a stack-position byte | Wire | done (`add_thing_stackpos`) |
| 841 | Message size check | Wire | done (inner `u16` length after the adler32, `initial_buffer_position` 8) |
| 841 | Death penalty curve: 10% to level 24, then falls by level; skills use the same percent | Mechanic | done (`death_penalty_model` curve from 841) |
| 841 | Blessings 8% each (was 10%); item loss by blessing count 30/55/75/90/100%; price by level | Mechanic | check |
| 841 | Stamina 42 h; regen 1 per 3 min after 10 min offline, top hour 1 per 12 min; +50% exp in hour 42 for premium | Mechanic | done (`StaminaRules::for_version`, `stamina.rs` `offline_regen`, `death.rs` `happy_hour_share`; regen only offline from 841) |
| 841 | 2 s attack delay after floor change, teleport, travel, levitate, house kick | Mechanic | check |
| 841 | True invisibility: invisible creatures are not sent | Wire + Mechanic | **gated at 780** (`monster_invis_removes_from_tile`, citing 8.0 source); the wiki puts it at 8.41, so check |

### 8.42

Client sends hardware and OS info (privacy policy). Optional to parse.

### 8.5 (Jul 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 850 | Black skull at 2× red frags, 45 days; restrictions; 100% PvP damage taken; respawn 40 HP / 0 mana | Mechanic + Wire | check (`BlackSkull` value exists) |
| 850 | Kill credit: last 20 damage dealers within 60 s | Mechanic | check (772 has 20-slot combat list) |
| 850 | Self-defence without PZ lock (normal PvP); attacking red/black gives yellow | Mechanic | check |
| 850 | No PZ lock for attacking party members | Mechanic | check |
| 850 | PZ-block and in-PZ icon bits | Wire | check |
| 850 | Server Log channel: system messages split from Default | Wire + Mechanic | check |
| 850 | GM-actions packet: 20 reasons (client-confirmed for 860) | Wire | done (`gm_actions_len` 20 from 850) |
| 850 | Marriage, elemental amulets with charges, lighter spellbooks, protected house yards | Content | check |

8.51 and 8.52 are client fixes.

### 8.53 (Nov 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 853 | World types renamed: Optional / Open / Hardcore PvP | Mechanic | check |
| 853 | War system (declared on website): justified war kills, PZ lock, guild-channel announcements | Mechanic | check |
| 853 *(854 per OTClient)* | War emblems on creatures | Wire | done (`creature_emblem_and_unpassable`, 854) |
| 853 | Optional PvP: no blocking (walk through after a 1 s bump), war-only paralyze, war-scoped walls | Mechanic | check |
| 853 | Stacking: top character takes clicked attacks; deeper characters cannot attack, cast area, loot or heal | Mechanic | check |
| 853 | Snap-back on bumping | Mechanic | check |
| 853 | Hardcore PvP: blessings allowed, no exp from player kills | Mechanic | check |
| 853 | Rookgaard can only be left at level 8–9 | Content | check |

### 8.54 (Dec 2009)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 854 | Creature packet: guild emblem byte (new creatures) and "unpassable" byte (always); `0x92` updates unpassable | Wire | done (`creature_emblem_and_unpassable`) |
| 854 | Snap-back only when stacking is possible | Mechanic | check |
| 854 | Creature products (light stackable loot) | Content | done for the 7.72 creatures' loot (`data/versions/860/monster`, 2010 loot lists) |

### 8.55 (Mar 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 855 | No loot when top damage dealer has 14 h stamina or less | Mechanic | done (`stamina_rules.no_loot_minutes`, `death_defer.rs` `stamina_destroys_loot`) |
| 855 | Happy hours: +50% for the first 2 h (down to hour 40); regen 1 per 10 min | Mechanic | done (`stamina_rules.happy_*`, `data/formulas/860.lua` `stamina.happyHour`) |
| 855 | In-game name report dialog | Wire *(inferred)* | check |
| 855 | Faster kick after banishment | Mechanic | check |

### 8.56 / 8.57 (May 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 856 | Statement and bot reports in game | Wire + Mechanic | check |
| 857 | NPCs and creatures cannot be reported | Mechanic | check |

### 8.6 (Jun 2010)

| Gate | Feature | Kind | Rust today |
|------|---------|------|------------|
| 860 | Attack and follow carry a u32 sequence; `0xA3` cancel-target echoes it | Wire | done (`attack_sequence`) |
| 860 | Runes and potions stackable (rune count is the stack count; weight per rune) | Content + Mechanic | done for runes (8.60 catalog flags them `Stackable`, as the 8.60 dat does); potions are in the catalog and stack too |
| 860 | Auto-stacking into existing stacks (potions, runes, food, NPC money, products) | Mechanic | done (`container_autostack_any_slot` from 860) |
| 860 | No loot bags: loot lies loose in the corpse | Content | check |
| 860 | Key ring removed (Jewelled Backpack) | Content | check |
| 860 | Achievements | Website | out of scope: shown only on the character page and highscores of the website (Updates/8.60 rev 320953); the 8.60 client has no achievement window or text |
| 860 | Unified spell text (only canonical words shown) | Mechanic | check |
| 860 | Field runes on Optional PvP last as long as on Open PvP | Mechanic | check |
| 860 | Statement reports from more channels | Mechanic | check |
| 860 | Captains can kick blockers | Content | check |
| 860 | Bank pays out only with enough capacity | Content | check |

The 8.60 client has the Rule Violations channel (Ctrl+R; client `0x9B`–`0x9D`, server `0xAE`–`0xB1`). The TFS 1.8
downgrade does not implement it, so it comes from the 7.72 code TFS-RUST already has: done
(`rule_request_772.rs`, checked byte for byte against the client in its 8.60 tests). The request, answer and
player-answer talk modes go out and come in as 9, 10 and 11. From 8.60 the reporter may cancel their own
request (`0x9D`); 7.72 lets only a gamemaster do that. No 8.60 server source confirms this.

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
- **Creatures.** `data/versions/860/monster`: 137 of the 7.72 creatures with their 8.60
  hit points, experience, element modifiers and immunities, and loot, from TibiaWiki as
  of 8.60. See [MONSTERS_860.md](MONSTERS_860.md).
- **Items.** `data/items/860/items.ron`: the 8.0 catalog sent under real 8.60 client ids,
  with runes stackable, plus 4969 8.1-8.60 items from the TFS 8.60 datapack. See
  [ITEM_IDS_860.md](ITEM_IDS_860.md).

- **NPC channel.** `caps.npc_channel` (820): dialogue answers go to their player only as
  `TALK_FROM_NPC`; the NPC tab's `TALK_TO_NPC` lines reach only NPCs; `0x9E` drops the player.
- **Rule Violations.** The 7.72 request queue on the 8.60 talk modes (`0xAE`-`0xB1` out,
  `0x9B`-`0x9D` in).
- **Stamina.** `StaminaRules`: 8.41 offline regen steps and premium hour, 8.55 two-hour band
  and no loot at 14 h.

- **NPC trades.** 158 NPCs open the 8.60 trade window on `trade` with their 8.60 goods and
  prices ([NPC_TRADES_860.md](NPC_TRADES_860.md)).

Not done yet: NPCs serving many players at once and keyword highlighting, the half
experience in the last 14 h of stamina (7.8), the 8.4 party and skill-buff spells and the
skill potions, creature attacks as of 8.60, and every row above still marked **check**.
Also open: Burst Arrow's black-skull rule (no black skull yet), creatures that cause freezing,
dazzled or cursed, the look text saying a weapon is not used "properly" below its level, and
the 8.60 shop fluid subtype (sent as a colour, the client may expect an index).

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
  `quest_log` (790), `death_dialog` (790), `container_item_limit`.

Things that disconnect the real client: talk types 4, 16 or 18 in `0xAA`; message
classes above 29 in `0xB4`; opcodes `0x0F` and `0x9E` from the server; an outfit
window with 0 or more than 25 outfits; a `0x0B` that is not 20 bytes.

The shipped client has the CipSoft RSA key, so it needs an IP and RSA changer.

## Open questions

Details in the ambiguity list of
[TIBIAWIKI_UPDATES_780_860.md](TIBIAWIKI_UPDATES_780_860.md#ambiguities).

1. Account-name login: 8.30 (wiki) or 8.40 (OTClient)?
2. War emblem byte: 8.53 (wiki) or 8.54 (OTClient)?
3. Monster invisibility: Rust gates it at 780 from the 8.0 source, but the wiki
   lists true invisibility in 8.41.
4. Which talk-type and message-class table 8.0 to 8.31 used (OTClient folds them together).
5. Settled: the wiki as of 8.60 (Updates/8.00 rev 167633) lists the level requirements but no
   penalty; "reduced by half" was added in 2019 (rev 780207). The 50% comes from TFS 8.60
   (`weapon_under_level_percent`).
6. Shared-exp split in 8.60: an equal split (wiki 8.1) plus the 8.4 bonus. The
   source's per-vocation bonus table is modern.
7. Not settled by the client: `0xB4` text colours, the `0xA0` fight, chase and
   secure values, the longest auto-walk path, and the container item limit.

Settled by the client: both report packets exist (`0xE7` GM banishment with the 7.72
layout, `0xF2` player report with the new layout).
