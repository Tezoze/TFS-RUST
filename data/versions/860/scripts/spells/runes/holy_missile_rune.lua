-- Holy Missile rune (8.60). TibiaWiki "Holy Missile" rev 313400 (2010-07-23).
-- Made with 300 mana and 3 soul at level 27; 5 charges; used from magic level 4 and
-- level 27.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3182, 5)
end

spell:soul(3)
spell:name("Holy Missile")
spell:words("ad,ori, san")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(27)
spell:mana(300)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HOLYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HOLYAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_HOLY)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 1.79 + 11 to floor(level / 5) + magicLevel * 3.75 + 24 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(0, 0, 1.79, 11, 3.75, 24)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3182)
rune:charges(5)
rune:level(27)
rune:runeMagicLevel(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
