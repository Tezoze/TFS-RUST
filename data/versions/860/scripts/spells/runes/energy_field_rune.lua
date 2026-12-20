-- Energy Field (8.60). TibiaWiki "Energy Field" rev 315305 (2010-07-31).
-- Made with 320 mana and 2 soul at level 18; 3 charges; used from magic level 3 and
-- level 18. The rest is the 7.72 script (data/scripts/spells/runes/energy_field_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(320)
spell:level(18)
spell:soul(2)
spell:isAggressive(false)
spell:name("Energy Field")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, vis")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3164, 3)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_ENERGYFIELD_PVP)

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

rune:runeMagicLevel(3)
rune:runeId(3164)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(18)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
