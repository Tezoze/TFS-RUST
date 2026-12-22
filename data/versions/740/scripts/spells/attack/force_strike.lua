-- 7.4 Force Strike (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MORTAREA)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)

function onGetFormulaValues(player, level, magicLevel)
	return player:computeSpell(45, 10, 1.403, 8, 2.203, 13)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:mana(20)
spell:magicLevel(2)
spell:isPremium(true)
spell:isAggressive(true)
spell:isBlockingWalls(true)
spell:needDirection(true)
spell:cooldown(1000)
spell:name("Force Strike")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ex,ori, mort")
spell:register()
