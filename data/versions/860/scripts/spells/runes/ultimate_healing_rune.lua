-- Ultimate Healing Rune (8.60). TibiaWiki "Ultimate Healing Rune" rev 307510 (2010-07-04); the 2010 wiki has no formula, so the heal keeps
-- the 7.72 script's 8.x coefficients (7.22, 44, 12.79, 79).
-- Made with 400 mana and 3 soul at level 24; 1 charge; used from magic level 4 and
-- level 24. The rest is the 7.72 script (data/scripts/spells/runes/ultimate_healing_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(400)
spell:level(24)
spell:soul(3)
spell:isAggressive(false)
spell:name("Ultimate Healing Rune")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ura, vita")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3160, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_HEALING)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_PARALYZE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)

function onGetFormulaValues(player, level, magicLevel)
	return player:computeHealSpell(250, 0, 7.22, 44, 12.79, 79, true)
end

combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(4)
rune:runeId(3160)
rune:charges(1)
rune:allowFarUse(true)
rune:needTarget(true)
rune:isAggressive(false)
rune:isBlocking(true)
rune:level(24)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
