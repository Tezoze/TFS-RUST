-- 7.4 Energy Field (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(80)
spell:magicLevel(5)
spell:isAggressive(false)
spell:name("Energy Field")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,evo, grav, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3164, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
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
rune:register()
