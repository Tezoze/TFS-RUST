-- 7.4 Challenge (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setArea(createCombatArea(AREA_SQUARE1X1))

function onTargetCreature(creature, target)
	return doChallengeCreature(creature, target)
end

combat:setCallback(CALLBACK_PARAM_TARGETCREATURE, "onTargetCreature")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:mana(90)
spell:magicLevel(4)
spell:isPremium(true)
spell:isAggressive(true)
spell:name("Challenge")
spell:vocation("Knight", "Elite Knight")
spell:words("ex,eta, res")
spell:cooldown(1000) -- 7.72 Challenge: CheckMana(..., 1000) in magic.cc
spell:register()
