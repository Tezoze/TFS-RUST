-- Enchant Spear (8.0). TibiaWiki "Enchant Spear" rev 110815 (2007-07-05), unchanged at 8.60 (rev 307027,
-- 2010-07-03): level 45, 350 mana, premium paladins; a spear (3277) in hand becomes an enchanted
-- spear (7367) for 3 soul.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3277, 7367, 1, CONST_ME_MAGIC_GREEN)
end

spell:soul(3)
spell:name("Enchant Spear")
spell:words("ex,eta, con")
spell:level(45)
spell:mana(350)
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
