-- 7.4 Conjure Arrow (docs/740.md): the 7.72 file with 7.4 requirements, costs and amount.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3447, 15, CONST_ME_MAGIC_BLUE)
end

spell:mana(40)
spell:magicLevel(2)
spell:isAggressive(false)
spell:name("Conjure Arrow")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()
