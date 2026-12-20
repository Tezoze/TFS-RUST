-- Energy Bomb (8.60). TibiaWiki "Energy Bomb" rev 307048 (2010-07-03).
-- Made with 880 mana and 5 soul at level 37; 2 charges; used from magic level 10 and
-- level 37. The rest is the 7.72 script (data/scripts/spells/runes/energybomb_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(880)
spell:level(37)
spell:soul(5)
spell:isAggressive(false)
spell:name("Energy Bomb")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, vis")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3149, 2)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_ENERGYFIELD_PVP)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUARE1X1))

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant, false)
end

rune:runeMagicLevel(10)
rune:runeId(3149)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(37)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
