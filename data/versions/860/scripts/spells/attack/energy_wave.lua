-- Energy Wave (8.60). TibiaWiki "Energy Wave" rev 299259 (2010-05-23); the 7.72 words were "exevo mort hur".
-- Damage: floor(level / 5) + magicLevel * 4.5 + 0 to floor(level / 5) + magicLevel * 9 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_ENERGYAREA)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUAREWAVE5))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(150, 50, 4.5, 0, 9, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Energy Wave")
spell:words("ex,evo, vis, hur")
spell:level(38)
spell:mana(170)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
