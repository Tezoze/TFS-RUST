local spell = Spell(SPELL_INSTANT)

spell:mana(880)
spell:level(37)
spell:soul(5)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Energybomb")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3149, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "energy", radius = 2 })

rune:runeMagicLevel(10)
rune:runeId(3149)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:register()
