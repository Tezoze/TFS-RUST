-- Conjure Sniper Arrow (8.0). TibiaWiki "Conjure Sniper Arrow" rev 120242 (2007-08-30), unchanged at
-- 8.60 (rev 277902, 2010-01-19): level 24, 160 mana, premium paladins; 5 sniper arrows (catalog
-- 7364) for 3 soul.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 0, 7364, 5, CONST_ME_MAGIC_BLUE)
end

spell:soul(3)
spell:name("Conjure Sniper Arrow")
spell:words("ex,evo, con, hur")
spell:level(24)
spell:mana(160)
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
