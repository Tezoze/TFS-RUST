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
| 7.72 | `data/` |
| 7.4 | `data/versions/740/`, then `data/` |
| 8.0 | `data/versions/800/`, then `data/` |
| 8.60 | `data/versions/860/`, `data/versions/800/`, then `data/` |
| 10.98 | `data/versions/1098/`, `data/versions/860/`, `data/versions/800/`, then `data/` |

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
| Food, and how long it feeds | `defs/foods.lua`; a version's file adds to the one in `data/`, and `[id] = false` takes a food away |
| Fishing, digging, ropes, scarabs | `defs/tools.lua` |
| Doors, special tiles | `defs/doors.lua`, `defs/tiles.lua` |
| Monsters and their loot | `monster/`, one file each |
| NPCs | `npc/scripts/`, their goods in `npc/catalogs/` |
| Weapons, wands | `scripts/weapons/` |
| Items | `items/items.ron`; for another version than 7.72 its `item_changes.ron`, see [Items](860/DATA_OVERLAYS.md#items) |
| Raids | `raids/raids.xml` and the files it names |
| Quest log, outfits | `XML/` |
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

`/reload spells` (and runes), `/reload talkactions`, `/reload npcs` and `/reload scripts` (event scripts)
load those again while the server runs. Everything else needs a restart. After a mistake in a spell or NPC
file the old spells or NPCs stay, and the log names the file.

## Script events

A script can watch or change what happens in the game. A kind of event that no script uses costs nothing.
Put `EventCallback` scripts in `scripts/eventcallbacks/`, `CreatureEvent` scripts in
`scripts/creaturescripts/` and timers in `scripts/globalevents/`; `/reload scripts` loads them again.

```lua
-- Nobody moves the item with this action id.
local ec = EventCallback
ec.onMoveItem = function(self, item, count, fromPosition, toPosition, fromCylinder, toCylinder)
	if item:getActionId() == 50001 then
		return RETURNVALUE_NOTMOVEABLE
	end
	return RETURNVALUE_NOERROR
end
ec:register()
```

Where the table says so, `false` refuses, and the scripts after that one are not asked. Returning nothing
changes nothing, and a script with an error counts as returning nothing. When several scripts change the
same number or text, each gets the answer of the one before.

| `EventCallback` | When | Return |
|-----------------|------|--------|
| `onMoveItem(player, item, count, from, to, fromCylinder, toCylinder)` | A player moves an item | A `RETURNVALUE_`, or `false` |
| `onItemMoved(...)`, same arguments | After the move | |
| `onMoveCreature(player, creature, from, to)` | A player pushes a creature | `false` refuses |
| `onLook(player, thing, position, distance, description)` | A player looks | The text to show, `false` for none |
| `onLookInTrade(player, partner, item, distance, description)` | A player looks at a traded item | The same |
| `onTradeRequest(player, target, item)` | A trade is offered | `false` refuses |
| `onTradeAccept(player, target, item, targetItem)` | Both accepted | `false` refuses |
| `onTradeCompleted(player, target, item, targetItem, isSuccess)` | The trade ended | |
| `onTurn(player, direction)` | A player turns | `false` refuses |
| `onChangeOutfit(creature, outfit)` | A new outfit is chosen | `false` refuses |
| `onHear(player, speaker, words, type)` | A player hears somebody talk | |
| `onReportBug(player, message, position, category)` | A bug is reported | |
| `onGainExperience(player, source, exp, rawExp)` | Before experience is added; `rawExp` is before rates | The new amount |
| `onLoseExperience(player, exp)` | Before a death takes experience | The new amount |
| `onGainSkillTries(player, skill, tries)` | A skill or the magic level trains by use | The new number |
| `onJoin(party, player)`, `onLeave(party, player)`, `onDisband(party)` | Party changes | `false` refuses, except when the player leaves the game |
| `onShareExperience(party, exp)` | Shared experience, before it is split | The new total |
| `onSpawn(monster, position, startup, artificial)` | A monster has appeared, with its loot | |
| `onDropLoot(monster, corpse)` | The corpse lies there with its loot, before `onDeath` | |

`onGainExperience` also runs for experience from killing players and from `player:addExperience`;
`source` is then the player killed, or `nil`.

A `CreatureEvent` has a name and runs only for creatures registered for it: `player:registerEvent("Name")`
in a login script, `monster:registerEvent("Name")` in `onSpawn`, or a line `events = { "Name" }` in the
monster's file. `onLogin`, `onLogout` and `onAdvance` run for every player without that.

| `CreatureEvent` | When | Return |
|-----------------|------|--------|
| `onLogin(player)`, `onLogout(player)` | | Must return `true`; anything else refuses |
| `onAdvance(player, skill, oldLevel, newLevel)` | A level or skill went up | |
| `onThink(creature, interval)` | Once a second | |
| `onHealthChange(creature, attacker, primaryDamage, primaryType, secondaryDamage, secondaryType, origin)` | Damage or healing, after armor and mana shield | The same four damage values, changed |
| `onPrepareDeath(creature, killer)` | A hit would kill | `false`: it takes no hit points |
| `onKill(creature, target)` | Something died that the creature did damage to; not for summons | |
| `onDeath(creature, corpse, killer, mostDamageKiller, lastHitUnjustified, mostDamageUnjustified)` | It died | |
| `onTextEdit(player, item, text)` | A player writes on an item | `false` refuses |
| `onExtendedOpcode(player, opcode, buffer)` | A message of a modified OTClient; answer with `player:sendExtendedOpcode(opcode, buffer)` | |
| `onModalWindow(player, id, buttonId, choiceId)` | 10.98: the answer to `ModalWindow(id, title, text)` that `:sendToPlayer(player)` showed; the choice is 255 when there was none | |

`onHealthChange` does not run for regeneration, food or `addHealth`. `origin` is 1 for poison, fire, energy
and fields, 2 for spells and runes, 3 for melee and 4 for distance weapons and wands.

A `GlobalEvent` with `:interval(milliseconds)` and `onThink`, or with `:time("18:30")` and `onTime`, runs by
the clock. The clock is looked at once a second.

These TFS events do not run, and the server warns when a script uses one: `onUseItem`,
`onLookInBattleList`, `onAreaCombat`, `onTargetCombat`, `onManaChange` and `onModalWindow`.

## Rates

| `config.lua` | Multiplies |
|--------------|------------|
| `rateExp`, or `experienceStages` | Experience |
| `rateSkill` | Training of weapon skills, shielding and fishing |
| `rateMagic` | Training of the magic level |
| `rateLoot` | The chance of each loot entry, not its amount. At 2, what dropped every second time always drops |
| `rateSpawn` | How fast killed monsters come back |

1 is the original speed and fractions work: 1.5. The server does not start with a rate that is not a
number, is negative or is above 10000, or with `rateSpawn = 0`. With `expStages = true` the stages
replace `rateExp`, and a mistake in `experienceStages` also stops the start. `player:addSkillTries` in a script is not
multiplied.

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
use it while your server runs. It prints mistakes: scripts that do not load, scripts in a folder that is
not read for their type or without `:register()`, misspelled settings and misspelled fields of monsters,
NPCs and `data/defs/`, monsters that spawns, raids or spells name but nobody made, items the client cannot
show. It does not run your scripts, so an error inside `onUse` shows only in the game.

In `config.lua` it finds values the server cannot use, misspelled keys and old keys that do nothing. A key
of your own is no mistake: a script reads it as text with `configManager.getString("myKey")`.

It also lists which spells and runes run natively and which run in Lua ([Spells](SPELLS.md)).

| Exit code | Meaning |
|-----------|---------|
| 0 | Nothing wrong |
| 1 | Warnings or errors, but the server would start |
| 2 | The server would not start |
