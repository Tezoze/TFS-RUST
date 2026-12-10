local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3446, 5, CONST_ME_MAGIC_BLUE)
end

spell:mana(140)
spell:level(17)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:soul(2)
spell:isAggressive(false)
spell:name("Conjure Bolt")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con, mort")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()