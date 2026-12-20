-- Wound Cleansing (8.60). TibiaWiki "Wound Cleansing" rev 277944 (2010-01-19); the 2010 words are "exana mort".
-- Heals floor(level / 5) + magicLevel * 4 + 25 to floor(level / 5) + magicLevel * 7.75 + 50 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeHealSpell(0, 0, 4, 25, 7.75, 50, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Wound Cleansing")
spell:words("ex,ana, mort")
spell:level(30)
spell:mana(65)
spell:isPremium(true)
spell:isAggressive(false)
spell:isSelfTarget(true)
spell:vocation("Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
