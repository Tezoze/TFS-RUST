-- Heavy Magic Missile rune (8.60). TibiaWiki "Heavy Magic Missile" rev 314838 (2010-07-28).
-- Made with 350 mana and 2 soul at level 25; 10 charges; used from magic level 3 and
-- level 25.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3198, 10)
end

spell:soul(2)
spell:name("Heavy Magic Missile")
spell:words("ad,ori, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(25)
spell:mana(350)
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
	-- floor(level / 5) + magicLevel * 0.81 + 4 to floor(level / 5) + magicLevel * 1.59 + 10 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(30, 10, 0.81, 4, 1.59, 10)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3198)
rune:charges(10)
rune:level(25)
rune:runeMagicLevel(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
