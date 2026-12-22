-- 7.4 Strong Haste (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_GREEN)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)

local condition = Condition(CONDITION_HASTE)
condition:setParameter(CONDITION_PARAM_TICKS, 30000)
condition:setParameter(CONDITION_PARAM_SPEED, 70)
combat:addCondition(condition)

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:isSelfTarget(true)
spell:mana(100)
spell:magicLevel(8)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Strong Haste")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,ani, gran, hur")
spell:cooldown(1000) -- 7.72 MagicGoStrength: CheckMana(..., 1000) in magic.cc
spell:register()
