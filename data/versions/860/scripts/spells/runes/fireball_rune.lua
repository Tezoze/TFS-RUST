-- Fireball rune (8.60). TibiaWiki "Fireball" rev 307049 (2010-07-03): one target since 8.0.
-- Made with 460 mana and 3 soul at level 27; 5 charges; used from magic level 4 and
-- level 27.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3189, 5)
end

spell:soul(3)
spell:name("Fireball")
spell:words("ad,ori, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(27)
spell:mana(460)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_FIREDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_FIREATTACK)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_FIRE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) + magicLevel * 1.81 + 10 to floor(level / 5) + magicLevel * 3 + 18 (TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(20, 5, 1.81, 10, 3, 18)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3189)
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
