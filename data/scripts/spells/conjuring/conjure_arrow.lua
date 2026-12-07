local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 3447, 10)
end

spell:mana(100)
spell:level(13)
spell:soul(1)
spell:isAggressive(false)
spell:name("Conjure Arrow")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()