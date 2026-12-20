-- Divine Missile (8.60). TibiaWiki "Divine Missile" rev 277909 (2010-01-19).
-- Damage: floor(level / 5) + magicLevel * 1.79 + 11 to floor(level / 5) + magicLevel * 3 + 18 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
-- With a target within 4 squares it hits the target, else the square in front (the spell page).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HOLYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HOLYDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_SMALLHOLY)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 1.79, 11, 3, 18)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Divine Missile")
spell:words("ex,ori, san")
spell:level(40)
spell:mana(20)
spell:isPremium(true)
spell:isAggressive(true)
spell:needTarget(true)
spell:range(4)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Paladin", "Royal Paladin")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
