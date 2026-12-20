-- Energy Beam (8.60). TibiaWiki "Energy Beam" rev 309306 (2010-07-08).
-- Damage: floor(level / 5) + magicLevel * 2.5 + 0 to floor(level / 5) + magicLevel * 4 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_ENERGYHIT)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_BEAM5))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(60, 20, 2.5, 0, 4, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Energy Beam")
spell:words("ex,evo, vis, lux")
spell:level(23)
spell:mana(40)
spell:isAggressive(true)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
