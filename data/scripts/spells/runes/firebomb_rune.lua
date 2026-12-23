local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(4)
spell:isAggressive(false)
spell:name("Firebomb")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,evo, mas, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3192, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "fire", radius = 2 })

rune:runeMagicLevel(5)
rune:runeId(3192)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:register()
