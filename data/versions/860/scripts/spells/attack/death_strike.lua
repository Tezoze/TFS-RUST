-- Death Strike (8.60). TibiaWiki "Death Strike" rev 277953 (2010-01-19); "Force Strike" redirects there (rev 131083).
-- Damage: floor(level / 5) + magicLevel * 1.403 + 8 to floor(level / 5) + magicLevel * 2.203 + 13 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
-- With a target within 3 squares the strike hits it, else the square in front (the spell page). Replaces the 7.72 Force Strike (removed.txt).
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_DEATHDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_SMALLCLOUDS)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_DEATH)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- The first two numbers are only read by the 7.72 "scale" formula mode.
	return player:computeSpell(0, 0, 1.403, 8, 2.203, 13)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Death Strike")
spell:id(87) -- the number NPCs teach it by
spell:words("ex,ori, mort")
spell:level(16)
spell:mana(20)
spell:isPremium(true)
spell:isAggressive(true)
spell:needTarget(true)
spell:range(3)
spell:needDirection(true)
spell:isBlockingWalls(true)
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
