-- Conjure Explosive Arrow (8.60). TibiaWiki "Conjure Explosive Arrow" rev 282904 (2010-03-01): 8 burst arrows for 3 soul.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 3449, 8, CONST_ME_MAGIC_BLUE)
end

spell:soul(3)
spell:name("Conjure Explosive Arrow")
spell:id(49) -- the number NPCs teach it by
spell:words("ex,evo, con, flam")
spell:level(25)
spell:mana(290)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
