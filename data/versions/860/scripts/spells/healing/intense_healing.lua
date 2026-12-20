-- Intense Healing (8.60). TibiaWiki "Intense Healing" rev 280646 (2010-02-15).
-- Heals floor(level / 5) + magicLevel * 3.184 + 20 to floor(level / 5) + magicLevel * 5.59 + 35 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeHealSpell(40, 20, 3.184, 20, 5.59, 35, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Intense Healing")
spell:words("ex,ura, gran")
spell:level(11)
spell:mana(70)
spell:isAggressive(false)
spell:isSelfTarget(true)
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
