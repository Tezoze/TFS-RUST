# Data-pack scripts (772 fork)

This tree is **not** stock TFS.

- A script registers itself; the script-registry XML files (`creaturescripts.xml`, `events.xml`, `movements.xml` and the rest) are gone. Do not bring them back.
- Each folder is read for its own type only: an `Action` in `talkactions/` does nothing, and the server warns about it at start. `creaturescripts/`, `globalevents/` and `eventcallbacks/` take each other's types.
- Every `.lua` file in these folders is loaded, unless its name starts with `#`; subfolders too, except in `creaturescripts/`, `weapons/` and `chatchannels/`. The two `hunt_pressure.lua` files are for load tests and need `loadTestScripts = true`. How a script and the built-in rules go together: `docs/OWN_CONTENT.md`. Spells and runes: `docs/SPELLS.md`.
- Monster loot is rolled **once, by the server, at spawn**. Death only moves that inventory onto the corpse. `onSpawn` may change the living monster's items. Do not add the TFS scripts that do this work a second time: `droploot.lua`, `default_onDropLoot.lua`, `regeneratestamina.lua`, `killstatistics.lua`, `playerdeath.lua`, the promotion part of `login.lua`, and the look and item-move defaults.
- Startup database work and the daily save clock belong to the server. Which events scripts can use, and what they return: `docs/OWN_CONTENT.md`. The only shipped GlobalEvent of a normal server is `globalevents/record.lua`.
