-- Conjure Piercing Bolt (8.0). TibiaWiki "Conjure Piercing Bolt" rev 123990 (2007-10-07), unchanged at
-- 8.60 (rev 277905, 2010-01-19): level 33, 180 mana, premium paladins; 5 piercing bolts (catalog
-- 7363) for 3 soul.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 7363, 5, CONST_ME_MAGIC_BLUE)
end

spell:soul(3)
spell:name("Conjure Piercing Bolt")
spell:words("ex,evo, con, grav")
spell:level(33)
spell:mana(180)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
if CLIENT_VERSION >= 810 then
	spell:group(2) -- 8.1 healing and support group
	spell:groupCooldown(1000)
else
	spell:cooldown(1000) -- like the 7.72 conjuring spells (CheckMana delay 1000)
end
spell:register()
