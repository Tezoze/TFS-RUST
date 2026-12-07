local spell = Spell(SPELL_INSTANT)

-- 7.72 `CreateFood` rolls count and kinds on the server's glibc stream (native).
function spell.onCastSpell(creature, variant)
	creature:conjureFood()
	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_GREEN)
	return true
end

spell:mana(120)
spell:level(14)
spell:soul(1) -- 7.72 spell 42 SoulPoints = 1 (magic.cc InitSpells)
spell:isAggressive(false)
spell:name("Food")
spell:vocation("Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:words("ex,evo, pan")
spell:cooldown(1000) -- 7.72 CreateFood: CheckMana(..., 1000) in magic.cc
spell:register()