-- Sudden Death rune (8.60). TibiaWiki "Sudden Death" rev 311192 (2010-07-15): death damage since 8.1.
-- Made with 985 mana and 5 soul at level 45; 3 charges; used from magic level 15 and
-- level 45.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3155, 3)
end

spell:soul(5)
spell:name("Sudden Death")
spell:words("ad,ori, gran, mort")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(45)
spell:mana(985)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_DEATHDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MORTAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_SUDDENDEATH)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 4.605 + 28 to floor(level / 5) + magicLevel * 7.395 + 46 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(150, 20, 4.605, 28, 7.395, 46)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3155)
rune:charges(3)
rune:level(45)
rune:runeMagicLevel(15)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
