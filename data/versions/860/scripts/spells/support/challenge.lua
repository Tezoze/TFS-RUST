-- Challenge (8.60). TibiaWiki "Challenge" rev 279803 (2010-02-06): 30 mana, level 20, premium,
-- elite knights only (it needs the promotion).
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

spell:name("Challenge")
spell:words("ex,eta, res")
spell:level(20)
spell:mana(30)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Elite Knight")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
