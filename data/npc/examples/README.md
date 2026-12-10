# NPC examples

Sample NPC scripts for the native `NpcType` / `NpcDialogue` API. They are **not**
loaded by the server (only `data/npc/scripts/` is). Copy one into `data/npc/scripts/`
and adjust it to use it.

- `banker.lua`: bank balance, deposit and withdraw, using a custom action's `vars.number`.
- `captain.lua`: boat travel with a money check before the custom teleport. The
  destinations are sample coordinates; set your own.
- `custom_smoke.lua`: minimal custom predicate and custom action (used by tests).
