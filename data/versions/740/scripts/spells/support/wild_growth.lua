-- 7.4 Wild Growth (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_CREATEITEM, 2130)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	local position = creature:getPosition()
	position:getNextPosition(creature:getDirection())
	local tile = Tile(position)
	if tile and tile:hasFlag(TILESTATE_PROTECTIONZONE) then
		creature:sendCancelMessage(RETURNVALUE_ACTIONNOTPERMITTEDINPROTECTIONZONE)
		creature:getPosition():sendMagicEffect(CONST_ME_POFF)
		return false
	end
	return combat:execute(creature, variant)
end

spell:mana(220)
spell:magicLevel(13)
spell:isPremium(true)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlocking(true, true)
spell:name("Wild Growth")
spell:vocation("Elder Druid")
spell:words("ex,evo, grav, vita")
spell:rule("wildGrowth") -- checks this before the mana is spent (docs/SPELLS.md)
spell:register()
