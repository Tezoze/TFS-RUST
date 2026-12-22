-- 7.4 Conjure Bolt (docs/740.md): the 7.72 file with 7.4 requirements, costs and amount.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 `CreateArrows` (`magic.cc:1848-1871`): `CreateAtCreature`, then `EFFECT_MAGIC_BLUE`.
	return creature:conjureItem(spell, 0, 3446, 10, CONST_ME_MAGIC_BLUE)
end

spell:mana(70)
spell:magicLevel(6)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:isAggressive(false)
spell:name("Conjure Bolt")
spell:vocation("Paladin", "Royal Paladin")
spell:words("ex,evo, con, mort")
spell:cooldown(1000) -- 7.72 CreateArrows: CheckMana(..., 1000) in magic.cc
spell:register()
