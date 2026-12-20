-- Hell's Core (8.60). TibiaWiki "Hell's Core" rev 257171 (2009-08-05).
-- Damage: floor(level / 5) + magicLevel * 7 + 0 to floor(level / 5) + magicLevel * 14 + 0 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_FIREDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_FIREAREA)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE5X5))

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 7, 0, 14, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Hell's Core")
spell:words("ex,evo, gran, mas, flam")
spell:level(60)
spell:mana(1200)
spell:isPremium(true)
spell:isAggressive(true)
spell:isBlockingWalls(true)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
