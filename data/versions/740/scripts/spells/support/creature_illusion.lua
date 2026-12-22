-- 7.4 Creature Illusion (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local condition = Condition(CONDITION_OUTFIT)
condition:setTicks(200000)

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	local returnValue = RETURNVALUE_NOERROR
	local monsterType = MonsterType(variant:getString())
	if not monsterType then
		returnValue = RETURNVALUE_CREATUREDOESNOTEXIST
	elseif not creature:hasFlag(PlayerFlag_CanIllusionAll) and not monsterType:isIllusionable() then
		returnValue = RETURNVALUE_NOTPOSSIBLE
	end

	if returnValue ~= RETURNVALUE_NOERROR then
		creature:sendCancelMessage(returnValue)
		creature:getPosition():sendMagicEffect(CONST_ME_POFF)
		return false
	end

	condition:setOutfit(monsterType:getOutfit())
	creature:addCondition(condition)
	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_BLUE)
	return true
end

spell:mana(100)
spell:magicLevel(10)
spell:isAggressive(false)
spell:hasParams(true)
spell:name("Creature Illusion")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,evo, res, ina")
spell:cooldown(1000) -- 7.72 CreatureIllusion: CheckMana(..., 1000) in magic.cc
spell:register()
