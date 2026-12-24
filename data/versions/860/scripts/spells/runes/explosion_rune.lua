-- Explosion rune (8.60). TibiaWiki "Explosion" rev 311500 (2010-07-16).
-- Made with 570 mana and 4 soul at level 31; 6 charges; used from magic level 6 and
-- level 31.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3200, 6)
end

spell:soul(4)
spell:name("Explosion")
spell:words("ad,evo, mas, hur")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent
spell:level(31)
spell:mana(570)
spell:isAggressive(false)
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_EXPLOSIONAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_FIRE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setArea(createCombatArea(AREA_CROSS1X1))

function onGetFormulaValues(player, level, magicLevel)
	-- floor(level / 5) to floor(level / 5) + magicLevel * 4.8 (c = 0, d = 4.8 on TibiaWiki "Formulae" rev 322095 (2010-08-22)).
	return player:computeSpell(60, 40, 0, 0, 4.8, 0)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeId(3200)
rune:charges(6)
rune:level(31)
rune:runeMagicLevel(6)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(true)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
