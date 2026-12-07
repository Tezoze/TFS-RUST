local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3449, 3, CONST_ME_MAGIC_BLUE)
end

spell:mana(290)
spell:level(25)
spell:soul(3)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Explosive Arrow")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con, flam")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()