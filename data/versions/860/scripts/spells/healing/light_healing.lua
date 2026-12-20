-- Light Healing (8.60). TibiaWiki "Light Healing" rev 321903 (2010-08-21).
-- Heals floor(level / 5) + magicLevel * 1.4 + 8 to floor(level / 5) + magicLevel * 1.795 + 11 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeHealSpell(20, 10, 1.4, 8, 1.795, 11, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Light Healing")
spell:words("ex,ura")
spell:level(9)
spell:mana(20)
spell:isAggressive(false)
spell:isSelfTarget(true)
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin", "Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
