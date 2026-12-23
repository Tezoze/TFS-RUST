# Building your own server

`clientVersion` in `config.lua` picks what you start from: 7.72, 8.0 or 8.60, each with its own
monsters, spells, items and rules, or 7.4 with `mechanicsVersion = 740`. Your own server goes on top,
in a folder of your own. You never edit `data/`, so an update of the server cannot conflict with your
work, and you always see what is yours. Nothing here needs recompiling.

## Start

```sh
cp config.lua.dist config.lua    # if you have none yet
mkdir own
```

In `config.lua`:

```lua
clientVersion = 860
dataLayers = { "own" }
```

`own/` is laid out like `data/`:

```
own/
  monster/dragon.lua                 a changed monster
  scripts/spells/firework.lua        a new spell
  raids/raids.xml                    your raids
  item_changes.ron                   changed and new items
  removed.txt                        shipped files you do not want
```

Check it, then start the server:

```sh
cargo run --release -- --check-data
cargo run --release
```

Git ignores `own/`. Make it a repository of its own, so your work has a history and a backup.

## The layers

The server looks for a file from the top down and takes the first one it finds. On 8.60:

```
own/                    yours
data/versions/860/      what 8.60 changed
data/versions/800/      what 8.0 changed
data/                   the 7.72 base
```

8.0 has no `860` layer, 7.4 has `data/versions/740/` on the base, and 7.72 is the base alone.

Changing `clientVersion` later changes the content under yours. Your files still load, but item looks
and the monsters and NPCs you copied belong to the version you made them for. Go through them.

`dataLayers` can list several folders, for example to keep a map apart. The last one wins. Paths count
from the folder the server is started in. A folder that does not exist stops the start, and so do two
folders of which one lies in the other.

## What a file does

| Your file | Effect |
|-----------|--------|
| Same path as a shipped file | Used instead of it |
| New path | Added |
| `item_changes.ron` | Added to the item list: changes and new items, see [Items](860/DATA_OVERLAYS.md#items) |
| `formulas/<version>.lua` | Lists only the values you change; the rest stay as shipped |
| `raids/raids.xml` | Lists only your raids; one with the name of a shipped raid replaces it |
| `removed.txt` | Takes shipped files away: one path per line, a line ending in `/` for a whole folder. Works for scripts, monsters, NPCs, raids, `defs/scarab_tiles.lua` and `XML/quests.xml` |

`<version>` is the version of the rules: `mechanicsVersion`, or `clientVersion` when that is not set.

Folders the server reads: `scripts/` with its `actions`, `movements`, `spells`, `talkactions`,
`eventcallbacks`, `globalevents`, `creaturescripts`, `weapons`, `chatchannels` and `lib` folders,
`lib/core`, `monster`, `npc/scripts`, `npc/catalogs`, `npc/lib`, `raids` and `world`. Single files:
`defs/{vocations,groups,doors,tools,tiles,scarab_tiles}.lua` and
`XML/{outfits,mounts,quests}.xml`. A file anywhere else is reported at the start.

To switch one of your scripts off, put a `#` before its name.

## Your scripts come first

A script of yours takes over whatever it registers, whatever its file is called:

- **Spells and runes.** The server runs many of them without Lua. For the words or the rune of your
  script it does not, so mana, checks and effect are what your script says.
- **Actions.** Your action is asked before the rules of the server (food, keys, doors, runes, tools)
  and before the shipped script. Return `true` when it dealt with the use, `false` to let them go on
  as if your script were not there. An action id goes before an item id: your action on the item id of
  a chest does not take over the quest chests.
- **Weapons.** Yours replaces the shipped one of that item. `onUseWeapon` runs only for distance
  weapons and ammunition; the server swings melee weapons and fires wands itself.
- **Movements.** Your script replaces the shipped script or teleport with the same action id. On an
  item id with a server rule (doors, traps, depot tiles) both run, the server's first.
- **Event scripts.** Yours need no entry in the server's list of allowed scripts. Only the TFS files
  that would do the server's own work a second time (loot, startup, server save) are refused.

A monster or NPC is one file. To change a shipped one, copy its file to the same path in your
folder: two files with the same creature name stop the start. Copy the one your version uses, the
first you find going down [the layers](#the-layers). `--check-data` names the file yours replaces.

## Your own ids

**50000 to 59999** is yours, for item ids, action ids, unique ids and storage keys. Shipped content
never uses it, and a test keeps it so.

The client does not know a new item id, so `disguise` names one it knows. This token looks like a
gold coin:

```ron
ItemChanges(
    changed: [],
    added: [
        Item(
            id: 50000,
            name: "vote token",
            disguise: 3031,
            flags: [Pickupable, Moveable, Stackable],
            weight: 10,
        ),
    ],
)
```

`Stackable` and the liquid kinds must be the same as on the item it looks like, or the client misreads
everything after it. `--check-data` checks that. `disguise` is the number the client uses. On 8.60 some
items have another number in the item list: take the `disguise` of their row there.

## Your own map

Put `mymap.otbm` in `world/` of your folder, with `mymap-spawn.xml` and `mymap-houses.xml` beside it,
and set `mapName = "mymap"`. Also set `useHouseAreaPrices = false`, or put a `house-prices.ron` for your
houses beside the map; without either the server does not start.

To add spawns to a shipped map, put them in `world/<map>-spawn-extra.xml`.

The shipped scripts and raids for places on the Tibia map do not fit another map. Leave them out with
`removed.txt`:

```
raids/
scripts/actions/map/
scripts/movements/map/
defs/scarab_tiles.lua
```

## Checking

`tfs-rust --check-data` reads the config and all content like a start does. It touches no database
and opens no port, so you can use it while your server runs. It lists what every file of yours does and
prints mistakes: scripts that do not load, files nothing reads, monsters that spawns or raids name
but nobody made, new or changed items the client cannot show. It does not run your scripts, so an
error inside `onUse` shows only in the game.

| Exit code | Meaning |
|-----------|---------|
| 0 | Nothing wrong |
| 1 | Warnings or errors, but the server would start |
| 2 | The server would not start |

## Docker

`own/` is not copied into the image. Mount it and your config on the `tfs` service in
`docker-compose.yml`, next to what is there:

```yaml
volumes:
  - ./config.lua:/srv/config.lua:ro
  - ./own:/srv/own:ro
```
