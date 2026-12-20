-- Conjure Power Bolt (8.60). TibiaWiki "Conjure Power Bolt" rev 263384 (2009-09-21): 10 power bolts for 4 soul, paladins.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 3450, 10, CONST_ME_MAGIC_BLUE)
end

spell:soul(4)
spell:name("Conjure Power Bolt")
spell:words("ex,evo, con, vis")
spell:level(59)
spell:mana(700)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
