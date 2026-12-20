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

## Chains

`DataPaths::overlay_chain` (`crates/tfs-rust-common/src/data_paths.rs`) is explicit:

| Version | Overlays, most specific first |
|---------|-------------------------------|
| 772 | none |
| 800 | `800` |
| 860 | `860`, `800` |
| 1098 | none |

A folder that does not exist is skipped, so a chain costs nothing until it has files.

## Rules

- A file in an overlay replaces the file with the same path below it, or adds a new one.
- `removed.txt` in an overlay lists paths relative to `data/` (one per line, `#` starts a
  comment) that the version does not have. A removal applies to the layers below.
- Files are loaded in the order of their path relative to the loader's folder, so an
  unchanged base loads in the same order as before.
- Scripts can read `CLIENT_VERSION` (e.g. `860`) for one-line differences. Use it for
  small logic only; data tables belong in an overlay file.
- Item catalogs (`data/items/<version>/items.ron`) and formulas
  (`data/formulas/<version>.lua`) stay whole per-version files.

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

The Lua loaders ask `LuaRuntime::files_in`, which merges the overlays when the folder is
inside the data folder given to `LuaRuntime::set_data_paths` (the server does that at
boot). A staging copy elsewhere (NPC reload) gets the base listing only. Monsters load
through `MonsterDatabase::load_paths`.

Not yet: the data libraries (`lib/`; the NPC libraries `npc/lib` are overlaid), talkactions,
creature scripts, the map and spawns. The AID move handlers compiled to Rust
(`aid_move_compile.rs`) read the base folder only.

## 8.60 overlay today

- `scripts/weapons/wands.lua`, `scripts/weapons/rods.lua`: the 8.60 wands and rods. Level,
  mana and element from TibiaWiki as of 8.60 (the last revision before 8.61,
  2010-08-23, cited per weapon); min-max damage from today's TibiaWiki range, which has
  the same average as the 2010 page. 8.1 renamed and re-elemented the 7.72 ones (wand of
  plague is the wand of decay, death 23-37) and 8.1/8.2 added northwind, springsprout
  and underworld rods and the draconia, starstorm and voodoo wands.
- `scripts/weapons/burst_arrow.lua`: the 8.0 burst arrow, distance skill and the arrow's
  attack instead of magic level, and it never misses (TibiaWiki "Burst Arrow" rev 301254).
- `monster/*.lua` (146 files): the 7.72 creatures with their 8.60 hit points,
  experience, element modifiers and immunities, loot, flags and changed attacks, written by
  `tools/monsters-860/build_monsters_860.py` from TibiaWiki as of 8.60. See
  [MONSTERS_860.md](MONSTERS_860.md).
- `scripts/chatchannels/`: Trade for characters with a vocation, Trade-Rookgaard (7.9, id 8)
  for those without, and the Party channel (8.4, id 9).
- `scripts/actions/other/enchanting.lua` (8.1 gem enchanting at the shrines) and
  `scripts/movements/other/swimming.lua` (8.1 swimming), keyed on their 8.60 item ids. See
  [README.md](README.md) (8.1).
- `scripts/actions/tools/skinning.lua` (7.8 skinning and dusting) and
  `scripts/actions/other/fluids.lua` (the 7.9 slime that cannot kill). See
  [MONSTERS_860.md](MONSTERS_860.md).
- `npc/scripts/*.lua`, `npc/catalogs/*_860.lua`: the 8.60 NPC trade windows, generated
  from TibiaWiki as of 8.60 ([NPC_TRADES_860.md](NPC_TRADES_860.md)).
- `npc/scripts/{norf,edala,humphrey,eremo,pydar}.lua`: the 8.41 blessing price by level,
  written by `tools/npc-blessings-860/build_blessings_860.py` (TibiaWiki "Blessings" rev
  317823). Eremo's input is his trade-window script: run the trade tool first.
- `npc/catalogs/bank_860.lua` and the banker scripts (Ebenizer, Eva, Ferks, Muzir, Rokyn,
  Suzy, Tesha): the 8.60 bank account ([BANK_860.md](BANK_860.md)). The trade generator
  keeps files it did not write.
- `scripts/actions/other/{construction_kits,windows,bed_modification_kits}.lua`: the 7.9-8.5
  furniture kits, window shutters and bed kits; `npc/lib/{marriage,destiny}.lua` with
  `npc/scripts/{lynda,brewster,the_oracle}.lua`: the 8.5 marriage and divorce, the 8.53
  Oracle and the Island of Destiny trip; new NPCs (Naji, Finarfin, Jefrey, Jessica, Murim,
  Paulie, Raffael, Znozel, Henricus). See
  [HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md).
