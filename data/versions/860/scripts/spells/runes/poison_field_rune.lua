-- Poison Field (8.60). TibiaWiki "Poison Field" rev 307074 (2010-07-03).
-- Made with 200 mana and 1 soul at level 14; 3 charges; used from magic level 0 and
-- level 14. The rest is the 7.72 script (data/scripts/spells/runes/poison_field_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(200)
spell:level(14)
spell:soul(1)
spell:isAggressive(false)
spell:name("Poison Field")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, pox")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3172, 3)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_POISON)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_POISONFIELD_PVP)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local tile = Tile(variant.pos)
	if tile then
		if tile:hasProperty(CONST_PROP_BLOCKSOLID) then
			creature:sendCancelMessage(RETURNVALUE_NOTENOUGHROOM)
			return false
		end
	end
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(0)
rune:runeId(3172)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(14)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
