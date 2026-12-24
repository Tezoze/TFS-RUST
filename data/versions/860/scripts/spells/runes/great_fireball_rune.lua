-- Great Fireball rune (8.60). TibiaWiki "Great Fireball" rev 307069 (2010-07-03).
-- Made with 530 mana and 3 soul at level 30; 4 charges; used from magic level 4 and
-- level 30.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3191, 4)
end

spell:soul(3)
spell:name("Great Fireball")
spell:words("ad,ori, mas, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(30)
spell:mana(530)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_FIREDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_FIREAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_FIRE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 1.2 + 7 to floor(level / 5) + magicLevel * 2.8 + 17 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(50, 15, 1.2, 7, 2.8, 17)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3191)
rune:charges(4)
rune:level(30)
rune:runeMagicLevel(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
