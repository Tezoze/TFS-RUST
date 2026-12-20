-- Divine Caldera (8.60). TibiaWiki "Divine Caldera" rev 280625 (2010-02-15).
-- Damage: floor(level / 5) + magicLevel * 4 + 0 to floor(level / 5) + magicLevel * 6 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HOLYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HOLYAREA)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 4, 0, 6, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Divine Caldera")
spell:words("ex,evo, mas, san")
spell:level(50)
spell:mana(160)
spell:isPremium(true)
spell:isAggressive(true)
spell:isBlockingWalls(true)
spell:vocation("Paladin", "Royal Paladin")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
