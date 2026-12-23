# Spells and runes

Every spell and rune is one Lua file in `data/scripts/spells/`; a version that differs has its own
copy in `data/versions/<version>/scripts/spells/`. Mana, level, vocations, words and waiting times are
all in the file. What the spell does is written in one of two ways.

**A rule**: the server knows how it works, the file gives the numbers. It runs without Lua.

```lua
local spell = Spell(SPELL_INSTANT)

spell:rule("haste", { speed = 30, seconds = 33 })

spell:mana(60)
spell:level(14)
spell:name("Haste")
spell:words("ut,ani, hur")
spell:vocation("Druid", "Elder Druid")
spell:register()
```

**A script**: `onCastSpell` does what you write. Take the `rule` line out when you write one: with
both, only the rule runs and the server warns, except for the [three rules that only check](#rules-that-only-check).

Change a number, say `/reload spells`, and it counts. New and removed files count too. A misspelled
setting, a missing one or a number out of range is reported in the log with the file's name, and as long
as one file is wrong the old spells stay, all of them. `tfs-rust --check-data` finds mistakes without a
start.

## What runs natively

`--check-data` also lists every spell and rune by what runs when it is cast:

- **By its rule.** No Lua.
- **As a simple combat script.** `onCastSpell` only calls `combat:execute`, and the file has nothing beside
  the `Combat`. The server reads such a file once and runs it without Lua. This needs no setting.
- **In Lua.** Everything else. That is no mistake: a script of your own can do what it wants.

## Rules for runes

Use `rune:rule(name, { ... })` with `Spell(SPELL_RUNE)`.

| Rule | Settings | What it does |
|------|----------|--------------|
| `damage` | [below](#damage) | Hurts the target, or everything in a circle |
| `field` | `field`, and `wall` or `radius` | Lays fields: `"fire"`, `"poison"`, `"energy"` or `"magicwall"`. `wall = 2`: two more squares to each side. `radius = 2`: a circle. Neither: one field |
| `destroyField` | | Removes a field |
| `curePoison` | | Ends poison |
| `desintegrate` | | Removes the movable items of a square next to the player |
| `chameleon` | `seconds` | Turns the player into an item |
| `paralyze` | `speed`, `seconds`, `soul` | The target loses `speed` percent of its own speed. `soul`: soul points it costs, 0 when left out |
| `convince` | `maxSummons` | Takes over a creature, if the player has fewer summons than that |
| `raiseDead` | `monster` | Turns the corpse on the square into this monster |

A healing rune is a script. Who it heals on a crowded square is `healingRunesPreferCaster` in
`data/formulas/<version>.lua`.

## Rules for spoken spells

Use `spell:rule(name, { ... })` with `Spell(SPELL_INSTANT)`.

| Rule | Settings | What it does |
|------|----------|--------------|
| `damage` | [below](#damage); needs `radius` | Hurts everything around the caster |
| `haste` | `speed`, `seconds`, `offset` | `speed` percent faster. `offset` is taken off the speed; left out, it is `hasteOffsets` of the formula file |
| `healFriend` | `heal`, `variation` or `magicMin`, `magicMax` | Heals the named player. The first pair is 7.72's: `heal`, more or less `variation`, scaled by level and magic level. The second is 8.1's: hit points per magic level, plus a fifth of the level |
| `challenge` | `radius` | Monsters in the circle attack the caster |
| `summon` | `maxSummons` | Summons the named monster |
| `illusion` | `seconds` | Makes the caster look like the named monster |
| `raiseDead` | `monster`, `radius` | Turns the corpses in the circle into this monster |
| `cancelInvisibility` | `radius` | Ends invisibility in the circle |
| `magicRope` | | Up through a rope spot |
| `levitate` | | One floor up or down |
| `stance` | `slot`, `seconds`, and the changes below | An 8.4 buff on the caster |
| `party` | `mana`, `seconds`, and the changes below | An 8.4 buff on the party |

`stance`: `slot` is `"knight"` or `"paladin"`; a new stance ends the running one of the same slot.
`weaponSkill`, `shielding`, `distance` and `speed` are percent, more or less. `noAttack`, `noSpells`,
`noSupportSpells` and `noBlock` take `true`.

`party`: `mana` grows with the number of members. `melee`, `distance`, `shielding` and `magic` are points.
`health` is given every `healthInterval` seconds.

## Damage

```lua
rune:rule("damage", {
	damage = 50, variation = 15, type = COMBAT_FIREDAMAGE,
	minMultiplier = true, radius = 4,
	effect = CONST_ME_FIREAREA, shoot = CONST_ANI_FIRE,
})
```

| Setting | Meaning |
|---------|---------|
| `damage` | Hit points before level and magic level count |
| `variation` | More or less this much; 0 when left out |
| `type` | `COMBAT_PHYSICALDAMAGE`, `COMBAT_FIREDAMAGE`, ... |
| `overTime` | `true`: the target burns, is poisoned or shocked instead (fire, earth, energy) |
| `minMultiplier` | `true`: a low level never brings the damage below `damage` |
| `radius` | A circle of this size. A rune without it needs a creature on the square |
| `effect`, `shoot` | `CONST_ME_*` and `CONST_ANI_*` |

A radius goes from 0 to 7, here and in the other rules. How level and magic level count is
`getSpellDamage` in the formula file. Attack and healing spells with other shapes, such as beams and
waves, are scripts with a `Combat`.

## Rules that only check

`findPerson`, `enchantStaff` and `wildGrowth` stand beside an `onCastSpell`. They refuse the spell before
the mana is spent, as 7.72 does (nobody of that name, no staff in the hand, no room for the plant). The
script does the rest.

## Costs

| Line | Meaning |
|------|---------|
| `spell:mana(60)` | Fixed mana |
| `spell:manaPerLevel(4)` | Mana for each level of the caster, added to `mana` |
| `spell:soul(5)` | Soul points |
| `spell:reagent(3147)` | This item has to be in a hand, or the spell fails before mana is spent. Rune makers name the blank rune. 10.98 does not check it, because it also takes the rune from bags |
