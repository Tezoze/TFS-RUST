local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3450, 1, CONST_ME_MAGIC_BLUE)
end

spell:mana(800)
spell:level(59)
spell:soul(3)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Conjure Power Bolt")
spell:vocation("Royal Paladin")
spell:words("ex,evo, con, vis")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()