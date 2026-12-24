-- 7.4 Ultimate Healing Rune (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(11)
spell:isAggressive(false)
spell:name("Ultimate Healing Rune")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ura, vita")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3160, 1)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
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
rune:cooldownSpellTime(false) -- on 7.7 it allows for another spell cast
rune:register()
