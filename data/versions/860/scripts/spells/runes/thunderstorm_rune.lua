-- Thunderstorm rune (8.60). TibiaWiki "Thunderstorm" rev 307057 (2010-07-03).
-- Made with 430 mana and 3 soul at level 28; 4 charges; used from magic level 4 and
-- level 28.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3202, 4)
end

spell:soul(3)
spell:name("Thunderstorm")
spell:words("ad,ori, mas, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(28)
spell:mana(430)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_ENERGYHIT)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGYBALL)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 1 + 6 to floor(level / 5) + magicLevel * 2.6 + 16 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(0, 0, 1, 6, 2.6, 16)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3202)
rune:charges(4)
rune:level(28)
rune:runeMagicLevel(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
