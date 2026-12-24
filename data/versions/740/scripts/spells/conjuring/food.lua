-- 7.4 Food (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- 7.72 `CreateFood` rolls count and kinds on the server's glibc stream (native).
function spell.onCastSpell(creature, variant)
	creature:conjureFood()
	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_GREEN)
	return true
end

spell:mana(30)
spell:magicLevel(0)
spell:needLearn(true) -- magic level 0, but taught
spell:isAggressive(false)
spell:name("Food")
spell:vocation("Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:words("ex,evo, pan")
spell:cooldown(1000) -- 7.72 CreateFood: CheckMana(..., 1000) in magic.cc
spell:register()
