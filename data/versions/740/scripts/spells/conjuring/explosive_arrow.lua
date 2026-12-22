-- 7.4 Explosive Arrow (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3449, 3, CONST_ME_MAGIC_BLUE)
end

spell:mana(120)
spell:magicLevel(10)
spell:isAggressive(false)
spell:name("Explosive Arrow")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con, flam")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()
