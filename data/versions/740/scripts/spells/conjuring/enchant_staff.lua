-- 7.4 Enchant Staff (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	-- 7.72 EnchantObject ends with GraphicalEffect(cr, 15).
	return creature:conjureItem(spell, 3289, 3321, 1, CONST_ME_MAGIC_GREEN)
end

spell:mana(80)
spell:magicLevel(22)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Enchant Staff")
spell:vocation("Master Sorcerer")
spell:words("ex,eta, vis")
spell:cooldown(1000) -- 7.72 EnchantObject: CheckMana(..., 1000) in magic.cc
spell:rule("enchantStaff") -- checks this before the mana is spent (docs/SPELLS.md)
spell:register()
