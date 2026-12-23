-- Intense Healing Rune (8.60). TibiaWiki "Intense Healing Rune" rev 307072 (2010-07-03); the 2010 wiki has no formula, so the heal keeps
-- the 7.72 script's 8.x coefficients (3.184, 20, 5.59, 35).
-- Made with 120 mana and 2 soul at level 15; 1 charge; used from magic level 1 and
-- level 15. The rest is the 7.72 script (data/scripts/spells/runes/intense_healing_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(120)
spell:level(15)
spell:soul(2)
spell:isAggressive(false)
spell:name("Intense Healing Rune")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ura, gran")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3152, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)

function onGetFormulaValues(player, level, magicLevel)
	return player:computeHealSpell(70, 30, 3.184, 20, 5.59, 35, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(1)
rune:runeId(3152)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:isAggressive(false)
rune:level(15)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
