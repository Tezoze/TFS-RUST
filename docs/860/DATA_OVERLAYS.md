# Per-version data overlays

`data/` is the 7.72 base. A client version that changed scripts or creatures has an
overlay folder, `data/versions/<version>/`, holding **only the files that differ**, at
the same relative path as in `data/`. The overlay folder is the list of what that version
changed.

```
data/scripts/weapons/wands.lua              7.72 wands (base)
data/versions/860/scripts/weapons/wands.lua 8.60 wands, replaces the base file on 8.60
data/versions/860/removed.txt               base files 8.60 does not have
```

How to change this data for your own server is in [OWN_CONTENT.md](../OWN_CONTENT.md). Item, action,
unique and storage ids 50000-59999 are the operator's; do not use them in shipped files.

## Chains

`DataPaths::overlay_chain` (`crates/tfs-rust-common/src/data_paths.rs`) is explicit:

| Version | Overlays, most specific first |
|---------|-------------------------------|
| 740 | `740` |
| 772 | none |
| 800 | `800` |
| 860 | `860`, `800` |
| 1098 | `1098`; for the items also `860`, `800` (`DataPaths::item_chain`) |

The version is `mechanicsVersion` from `config.lua`, which defaults to `clientVersion`. 740
is the only one that differs from its client (772); any other mix is refused at start.

A folder that does not exist is skipped, so a chain costs nothing until it has files.

## Rules

- A file in an overlay replaces the file with the same path below it, or adds a new one.
- `removed.txt` in an overlay lists paths relative to `data/` (one per line, `#` starts a
  comment, a line ending in `/` names a whole folder) that the version does not have. A removal
  applies to the layers below.
- Files are loaded in the order of their path relative to the loader's folder, so an
  unchanged base loads in the same order as before.
- Scripts can read `MECHANICS_VERSION` (rules, e.g. `740`) and `CLIENT_VERSION` (packets,
  e.g. `772`) for one-line differences. They differ only for 7.4. Use them for small logic only; data tables belong in an overlay file.
- Formulas (`data/formulas/<version>.lua`) are per-version files, but one can build on another:
  `860.lua` sets `formulas.base = 800` and lists only what changed after 8.0.
- Items are merged by field, not by file. See below.
- `defs/foods.lua` is merged by row: an overlay's file lists only the foods the version adds or
  changes, and `[id] = false` takes one away.

## Items

`data/items/items.ron` is the one full item catalog (7.72). An overlay's `item_changes.ron`
holds only what that version changed, and `ItemDatabase::load_version` applies the chain in
order: base, 8.0, 8.60, 10.98 (7.4 is the base plus its own file). A fix to a base row reaches every version, except the fields a
version changes itself. 7.72 loads the base alone.
The file of 10.98 is written by `tools/items-1098/build_items_1098.py`.

```ron
ItemChanges(
    changed: [
        Change(id: 102, disguise: 4515),
        Change(id: 3280, name: "fire sword",
            attack: 24,
            element: Element(kind: Fire, damage: 11),
            add_flags: [Stackable],
            remove_flags: [Moveable],
            unset: [vocations],
        ),
    ],
    added: [
        Item(id: 8023, name: "royal crossbow"),
    ],
)
```

- `changed`: the fields that differ. Flags change one by one (`add_flags`, `remove_flags`),
  and `unset` drops a field the version does not have.
- `added`: whole rows for types new in that version.
- The loader refuses an unknown field, a change to an id the layers below do not have, two
  changes to one id and an added id that is taken.
- A `disguise` in the base names a 7.72 type. 8.60 client ids differ, so 8.60 needs its own
  `disguise` for such a row unless that type kept its id; the `base_rows_reach_every_version`
  test finds a missing one.

`tools/items-860/item_catalog.py 860 3280` prints a merged row, `item_catalog.py 860` the
whole 8.60 catalog. `item_catalog.py --check` (run in CI) fails when a changes file repeats
a value of the layer below or is not laid out as the tool writes it.

### The place of an item in the stack

The client sorts the things on a field by its own `Tibia.dat`: ground, border, bottom, top, creatures,
ordinary objects. The server names a thing by its place in that stack, so it must sort them the same way
(`AlwaysOnTop` with `always_on_top_order` 1, 2 or 3; without the flag an item is an ordinary object).
A wrong one crashes the 8.00 client when a player steps off it.

- 8.0 made closed doors, small stones, ant trails and more into ordinary objects, and wooden floors into
  borders. The 7.72 base is right for the 7.72 client and stays.
- `Stackable` must be the client's too. The client reads one more byte for such an item, and without it reads
  the rest of the map wrongly.
- `tools/items-860/stack_order.py` compares both catalogs with the clients, corrects the changes files and
  writes the lists in `crates/tfs-rust-content/tests/fixtures/`. The test `stack_order` reads those, so it
  needs no client. Run the tool after adding items.
- An open door lies on top and a closed one is an ordinary object. When a door changes, the server
  takes it out of the stack and puts it in again (`changed_items_restack`, on from 8.0).

### Looks, effects and missiles

The 8.00 client has creature looks up to 266, magic effects up to 35 and missiles up to 28; the 8.60 client
367, 70 and 42. A higher number stops the client. The server does not send one (`Codec::client_limits`), and the
tests `client_limits_tests` find it in the data. A file of `versions/800` that 8.60 uses too must keep to the 8.00
numbers, or ask for `CLIENT_VERSION`.

Items are the same: the 8.00 client has 100 to 7475, the 8.60 client 100 to 11703. Scripts and gamemasters
cannot create another one.

## What goes through the overlays

| Loader | Folder |
|--------|--------|
| Weapons | `scripts/weapons` |
| Spells | `scripts/spells` (recursive) |
| Actions | `scripts/actions` (recursive) |
| NPC definitions, trade catalogs and shared NPC libraries | `npc/scripts`, `npc/catalogs`, `npc/lib` |
| Monsters | `monster` (recursive) |
| Chat channels | `scripts/chatchannels` |
| Move events | `scripts/movements` (recursive) |
| Talkactions | `scripts/talkactions` (recursive) |
| Event scripts | `scripts/eventcallbacks`, `scripts/globalevents`, `scripts/creaturescripts` |
| Lua libraries | `lib/core`, `scripts/lib`, `scripts/*.lua` |
| Raids | `raids/raids.xml` (a version's own list replaces the whole list) and the raid files |
| Map | the file and what lies beside it: spawns, houses, travel, prices |
| Single files (`DataPaths::file`) | `defs/{vocations,groups,doors,tools,tiles,scarab_tiles}.lua`, `XML/{outfits,quests}.xml` |

The Lua loaders ask `LuaRuntime::files_in`, which merges the overlays when the folder is
inside the data folder given to `LuaRuntime::set_data_paths` (the server does that at
boot). A staging copy elsewhere (NPC reload) gets the base listing only. Monsters load
through `MonsterDatabase::load_paths`.

Spells with a `Combat` and floor teleports written as the shipped ones are run without Lua
(`spell_combat_compile.rs`, `aid_move_compile.rs`); they are read through the same overlays.

## 8.0 overlay today

The 7.8, 7.9 and 8.0 content. 8.60 loads it too (chain `860`, `800`); a file that changed
by 8.60 has its 8.60 copy in `versions/860`. Values are from TibiaWiki revisions before
8.1 (2007-12-11), cited in each file's header.

- `scripts/spells/attack/{fierce_berserk,groundshaker,whirlwind_throw}.lua`,
  `scripts/spells/conjuring/{enchant_spear,conjure_sniper_arrow,conjure_piercing_bolt}.lua`:
  the 8.0 spells, the same in 8.0 and 8.60. The 8.1 exhaustion groups are set only when
  `CLIENT_VERSION >= 810`. `berserk.lua` (120 mana) and `ethereal_spear.lua` (35 mana)
  are the 8.0 values; 8.60 has its own copies (115 and 25).
- `scripts/actions/other/potions.lua`: the 8.0 skill potions only (Berserk, Mastermind,
  Bullseye); the 8.60 file replaces it with the 8.1 potions added.
- `scripts/weapons/burst_arrow.lua`: the 8.0 burst arrow, distance skill and the arrow's
  attack instead of magic level, and it never misses (TibiaWiki "Burst Arrow" rev 126101
  and 301254).
- `scripts/chatchannels/`: Trade for characters with a vocation, Trade-Rookgaard (7.9, id 8)
  for those without.
- `npc/lib/busy_800.lua`: the 7.8 busy captains ("bring me to <city>") and the 7.9 busy
  healers. It wraps `NpcDialogue` and adds BUSY rules built from each NPC's own rules, so
  no NPC file is copied; it does nothing from 8.2 (NPC channel), so 8.60 is unchanged.
- `scripts/actions/tools/skinning.lua` (7.8 skinning and dusting, 8.0 ice carving) and
  `scripts/actions/other/fluids.lua` (the 7.9 slime that cannot kill). See
  [MONSTERS_860.md](MONSTERS_860.md).
- `npc/catalogs/bank_800.lua` (key `bank-800`) and the banker scripts (Ebenizer, Eva,
  Ferks, Muzir, Rokyn, Suzy, Tesha): the 7.9 bank account ([BANK_860.md](BANK_860.md)).
  8.60 has its own `tesha.lua` (trade window plus the bank).

## 8.60 overlay today

- `scripts/weapons/wands.lua`, `scripts/weapons/rods.lua`: the 8.60 wands and rods. Level,
  mana and element from TibiaWiki as of 8.60 (the last revision before 8.61,
  2010-08-23, cited per weapon); min-max damage from today's TibiaWiki range, which has
  the same average as the 2010 page. 8.1 renamed and re-elemented the 7.72 ones (wand of
  plague is the wand of decay, death 23-37) and 8.1/8.2 added northwind, springsprout
  and underworld rods and the draconia, starstorm and voodoo wands.
- `monster/*.lua`: 146 files with the 7.72 creatures with their 8.60 hit points,
  experience, element modifiers and immunities, loot, flags and changed attacks, written by
  `tools/monsters-860/build_monsters_860.py` from TibiaWiki as of 8.60; and 222 creatures that came
  from 7.8 to 8.60 (first line `-- 8.60 creature`). See [MONSTERS_860.md](MONSTERS_860.md).
- `defs/doors.lua`: the 7.72 door table plus the doors added from 7.8 to 8.60. It replaces the base
  file, so a change to a 7.72 row belongs in both (`doors_860_match_the_item_catalog` checks).
- `scripts/chatchannels/party.lua`: the Party channel (8.4, id 9).
- `scripts/spells`, `scripts/actions/other/potions.lua`: the 8.1-8.60 spells and potions
  ([SPELLS_POTIONS_860.md](SPELLS_POTIONS_860.md)).
- `scripts/actions/other/enchanting.lua` (8.1 gem enchanting at the shrines) and
  `scripts/movements/other/swimming.lua` (8.1 swimming), keyed on their 8.60 item ids. See
  [README.md](README.md) (8.1).
- `npc/scripts/*.lua`, `npc/catalogs/*_860.lua`: the 8.60 NPC trade windows, generated
  from TibiaWiki as of 8.60 ([NPC_TRADES_860.md](NPC_TRADES_860.md)).
- `npc/scripts/{norf,edala,humphrey,eremo,pydar}.lua`: the 8.41 blessing price by level,
  written by `tools/npc-blessings-860/build_blessings_860.py` (TibiaWiki "Blessings" rev
  317823). Eremo's input is his trade-window script: run the trade tool first.
- `npc/scripts/tesha.lua`: her 8.60 trade window plus the bank from `bank-800`. The other
  7.72 bankers come from the 8.0 overlay. The trade generator keeps files it did not write.
- `scripts/actions/other/{construction_kits,windows,bed_modification_kits}.lua`: the 7.9-8.5
  furniture kits, window shutters and bed kits; `npc/lib/{marriage,destiny}.lua` with
  `npc/scripts/{lynda,brewster,the_oracle}.lua`: the 8.5 marriage and divorce, the 8.53
  Oracle and the Island of Destiny trip; new NPCs (Naji, Finarfin, Jefrey, Jessica, Murim,
  Paulie, Raffael, Znozel with the `bank-800` catalog, Henricus). See
  [HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md).
