-- 7.4 Envenom (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(7)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Envenom")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, res, pox")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3179, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITBYPOISON)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

local condition = Condition(CONDITION_POISON)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local cycles = -creature:computeDamage(70, 20, true)
	condition:setParameter(CONDITION_PARAM_CYCLE, cycles)
	condition:setParameter(CONDITION_PARAM_COUNT, 3)
	condition:setParameter(CONDITION_PARAM_MAX_COUNT, 3)
	condition:setParameter(CONDITION_PARAM_OWNERGUID, creature:getGuid())
	local target = Creature(variant.number)
	if target then
		target:addCondition(condition)
	end
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(4)
rune:runeId(3179)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:register()
