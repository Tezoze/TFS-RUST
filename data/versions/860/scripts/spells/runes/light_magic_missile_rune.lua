-- Light Magic Missile rune (8.60). TibiaWiki "Light Magic Missile" rev 311509 (2010-07-16).
-- Made with 120 mana and 1 soul at level 15; 10 charges; used from magic level 0 and
-- level 15.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3174, 10)
end

spell:soul(1)
spell:name("Light Magic Missile")
spell:words("ad,ori, min, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(15)
spell:mana(120)
spell:isAggressive(false)
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_ENERGYHIT)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 0.4 + 2 to floor(level / 5) + magicLevel * 0.81 + 4 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(15, 5, 0.4, 2, 0.81, 4)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3174)
rune:charges(10)
rune:level(15)
rune:runeMagicLevel(0)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
