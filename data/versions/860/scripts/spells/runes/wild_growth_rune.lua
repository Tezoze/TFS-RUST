-- Wild Growth rune (8.60). TibiaWiki "Wild Growth" rev 319249 (2010-08-08): made with 600 mana and 5 soul at
-- level 27 by elder druids (premium); 2 charges; used from magic level 8 and level 27. Creates rush wood (2130).
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3156, 2)
end

spell:soul(5)
spell:name("Wild Growth")
spell:words("ad,evo, grav, vita")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(27)
spell:mana(600)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Elder Druid")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_EARTH)
combat:setParameter(COMBAT_PARAM_CREATEITEM, 2130)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	if variant.pos then
		local tile = Tile(variant.pos)
		if tile:hasProperty(CONST_PROP_BLOCKSOLID) then
			creature:sendTextMessage(MESSAGE_STATUS_SMALL, Game.getReturnMessage(RETURNVALUE_NOTENOUGHROOM))
			return false
		end
	end
	return combat:execute(creature, variant)
end

rune:runeId(3156)
rune:charges(2)
rune:level(27)
rune:runeMagicLevel(8)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true, true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
