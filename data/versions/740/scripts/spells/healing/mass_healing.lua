-- 7.4 Mass Healing (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))

function onGetFormulaValues(player, level, magicLevel)
	return player:computeHealSpell(200, 40, 5.7, 26, 10.43, 62, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:mana(150)
spell:magicLevel(19)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Mass Healing")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,ura, gran, mas, res")
spell:cooldown(1000) -- 7.72 MassHeal: CheckMana(..., 1000) in magic.cc
spell:register()
