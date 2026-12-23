-- Conjure Poisoned Arrow (8.60). TibiaWiki "Conjure Poisoned Arrow" rev 257730 (2009-08-07): 7 poison arrows for 2 soul.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 3448, 7, CONST_ME_MAGIC_BLUE)
end

spell:soul(2)
spell:name("Conjure Poisoned Arrow")
spell:id(48) -- the number NPCs teach it by
spell:words("ex,evo, con, pox")
spell:level(16)
spell:mana(130)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
