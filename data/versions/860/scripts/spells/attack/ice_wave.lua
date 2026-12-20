-- Ice Wave (8.60). TibiaWiki "Ice Wave" rev 274110 (2009-12-19).
-- Damage: floor(level / 5) + magicLevel * 0.81 + 4 to floor(level / 5) + magicLevel * 2 + 12 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ICEDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_ICEAREA)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_WAVE4))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 0.81, 4, 2, 12)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Ice Wave")
spell:words("ex,evo, frigo, hur")
spell:level(18)
spell:mana(25)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Druid", "Elder Druid")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
