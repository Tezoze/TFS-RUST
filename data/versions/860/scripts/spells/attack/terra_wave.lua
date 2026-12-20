-- Terra Wave (8.60). TibiaWiki "Terra Wave" rev 294061 (2010-04-21).
-- Damage: floor(level / 5) + magicLevel * 3.5 + 0 to floor(level / 5) + magicLevel * 7 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_SMALLPLANTS)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUAREWAVE5))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 3.5, 0, 7, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Terra Wave")
spell:words("ex,evo, tera, hur")
spell:level(38)
spell:mana(210)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Druid", "Elder Druid")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
