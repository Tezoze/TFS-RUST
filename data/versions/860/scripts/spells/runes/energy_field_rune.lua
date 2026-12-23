-- Energy Field (8.60). TibiaWiki "Energy Field" rev 315305 (2010-07-31).
-- Made with 320 mana and 2 soul at level 18; 3 charges; used from magic level 3 and
-- level 18. The rest is the 7.72 script (data/scripts/spells/runes/energy_field_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(320)
spell:level(18)
spell:soul(2)
spell:isAggressive(false)
spell:name("Energy Field")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3164, 3)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "energy" })

rune:runeMagicLevel(3)
rune:runeId(3164)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(18)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
