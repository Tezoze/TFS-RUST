# Building your own server

`clientVersion` in `config.lua` picks what you start from: 7.72, 8.0 or 8.60, each with its own
monsters, spells, items and rules, or 7.4 with `mechanicsVersion = 740`. Then you change the files in
`data/`. Nothing here needs recompiling: start the server again and your changes count.

Keep your changes in git, in a branch or a fork. `git diff` then always shows what is yours, and
`git merge` brings in updates of the server.

## Which file to change

`data/` holds 7.72. What a version does differently lies in `data/versions/<version>/`, at the same
path. The server takes the first one it finds:

| Your version | Looks in |
|--------------|----------|
| 7.72, 10.98 | `data/` |
| 7.4 | `data/versions/740/`, then `data/` |
| 8.0 | `data/versions/800/`, then `data/` |
| 8.60 | `data/versions/860/`, `data/versions/800/`, then `data/` |

So on 8.60 the dragon is `data/versions/860/monster/dragon.lua`; changing `data/monster/dragon.lua` does
nothing there. A new file can go in `data/` or in the folder of your version.

To take a file away, delete it. If another folder further down has it too, add its path to the
`removed.txt` of your version. A `#` before the name of a script switches it off.

## Where things are

| To change | Look in |
|-----------|---------|
| Spells and runes | `scripts/spells/`: [SPELLS.md](SPELLS.md) |
| Damage, armor, speed, experience, death, PvP, who heals whom | `formulas/<version>.lua`; every value has a comment |
| Vocations | `defs/vocations.lua` |
| Food, and how long it feeds | `defs/foods.lua` |
| Fishing, digging, ropes, scarabs | `defs/tools.lua` |
| Doors, special tiles | `defs/doors.lua`, `defs/tiles.lua` |
| Monsters and their loot | `monster/`, one file each |
| NPCs | `npc/scripts/`, their goods in `npc/catalogs/` |
| Weapons, wands | `scripts/weapons/` |
| Items | `items/items.ron`; for another version than 7.72 its `item_changes.ron`, see [Items](860/DATA_OVERLAYS.md#items) |
| Raids | `raids/raids.xml` and the files it names |
| Quest log, outfits, mounts | `XML/` |
| Commands | `scripts/talkactions/` |
| Everything about the server itself | `config.lua` |

`<version>` is `mechanicsVersion`, or `clientVersion` when that is not set.

## Scripts and built-in rules

Food, keys, doors, tools, runes and the traps of 7.72 are built into the server, because they run all the
time and seldom change. A script goes before them:

- **Actions.** Your action on an item is asked first. Return `true` when it dealt with the use, `false`
  to let the built-in rule go on as if your script were not there. An action id goes before an item id:
  your action on the item id of a chest does not take over the quest chests.
- **Movements.** A step script on the item id of a trap replaces the built-in trap.
- **Spells and runes.** A file with `onCastSpell` runs it; one with a `rule` line runs without Lua.
- **Weapons.** `onUseWeapon` runs for distance weapons and ammunition only; the server swings melee
  weapons and fires wands itself.

An action on the item id of a door goes before the door rule. An action on the action id of a door is not
asked, because quest doors share that number with their chest.

Two files should not register the same item, words or action id: only one of them counts. To change what
a shipped script does, edit that script.

`/reload talkactions`, `/reload npcs` and `/reload scripts` (event scripts) load those again while the
server runs. Everything else needs a restart.

## Your own ids

**50000 to 59999** is yours, for item ids, action ids, unique ids and storage keys. Shipped content
never uses it, and a test keeps it so.

The client does not know a new item id, so `disguise` names one it knows. This token looks like a
gold coin. It is a row of `items.ron`, or of `added` in `item_changes.ron`:

```ron
Item(
    id: 50000,
    name: "vote token",
    disguise: 3031,
    flags: [Pickupable, Moveable, Stackable],
    weight: 10,
),
```

`Stackable` and the liquid kinds must be the same as on the item it looks like, or the client misreads
everything after it. `--check-data` checks that. `disguise` is the number the client uses. On 8.60 some
items have another number in the item list: take the `disguise` of their row there.

## Your own map

Put `mymap.otbm` in `data/world/`, with `mymap-spawn.xml` and `mymap-houses.xml` beside it, and set
`mapName = "mymap"`. Also set `useHouseAreaPrices = false`, or put a `house-prices.ron` for your houses
beside the map; without either the server does not start.

To add spawns to a shipped map, put them in `data/world/<map>-spawn-extra.xml`.

The shipped scripts and raids for places on the Tibia map do not fit another map. Remove
`scripts/actions/map/`, `scripts/movements/map/`, `defs/scarab_tiles.lua` and the raids, in `data/` and in
the folders of your version.

## Checking

```sh
cargo run --release -- --check-data
```

reads the config and all content like a start does. It touches no database and opens no port, so you can
use it while your server runs. It prints mistakes: scripts that do not load, misspelled settings,
monsters that spawns, raids or spells name but nobody made, items the client cannot show. It does not run
your scripts, so an error inside `onUse` shows only in the game.

| Exit code | Meaning |
|-----------|---------|
| 0 | Nothing wrong |
| 1 | Warnings or errors, but the server would start |
| 2 | The server would not start |
