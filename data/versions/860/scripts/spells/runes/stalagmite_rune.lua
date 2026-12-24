-- Stalagmite rune (8.60). TibiaWiki "Stalagmite" rev 308854 (2010-07-07); item 3179 was the 7.72 envenom rune.
-- Made with 350 mana and 2 soul at level 24; 10 charges; used from magic level 3 and
-- level 24.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3179, 10)
end

spell:soul(2)
spell:name("Stalagmite")
spell:words("ad,ori, tera")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(24)
spell:mana(350)
spell:isAggressive(false)
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_STONES)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_EARTH)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 0.81 + 4 to floor(level / 5) + magicLevel * 1.59 + 10 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(0, 0, 0.81, 4, 1.59, 10)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3179)
rune:charges(10)
rune:level(24)
rune:runeMagicLevel(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
