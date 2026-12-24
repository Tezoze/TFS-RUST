-- 7.4 Energy Beam (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_EXPLOSIONHIT)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_BEAM5))

function onGetFormulaValues(player, level, magicLevel)
	return player:computeSpell(60, 20, 2.5, 0, 4, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:mana(100)
spell:magicLevel(10)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:name("Energy Beam")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ex,evo, vis, lux")
spell:register()
