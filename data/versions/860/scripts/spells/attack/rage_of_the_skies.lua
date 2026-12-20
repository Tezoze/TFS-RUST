-- Rage of the Skies (8.60). TibiaWiki "Rage of the Skies" rev 259626 (2009-08-17); same words as the removed Ultimate Explosion.
-- Damage: floor(level / 5) + magicLevel * 5 + 0 to floor(level / 5) + magicLevel * 12 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_BIGCLOUDS)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE6X6))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 5, 0, 12, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Rage of the Skies")
spell:words("ex,evo, gran, mas, vis")
spell:level(55)
spell:mana(650)
spell:isPremium(true)
spell:isAggressive(true)
spell:isBlockingWalls(true)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
