-- Ethereal Spear (8.60). TibiaWiki "Ethereal Spear" rev 280617 (2010-02-15): needs a target, range 7.
-- Damage (TibiaWiki "Formulae" rev 322095 (2010-08-22)): (distance + 25) / 3 + level / 5 to distance + 25 + level / 5.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_NONE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ETHEREALSPEAR)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, skill, attack, factor)
	local levelBonus = math.floor(player:getLevel() / 5)
	local base = player:getEffectiveSkillLevel(SKILL_DISTANCE) + 25
	return -(base / 3 + levelBonus), -(base + levelBonus)
end

combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Ethereal Spear")
spell:words("ex,ori, con")
spell:level(23)
spell:mana(25)
spell:isPremium(true)
spell:isAggressive(true)
spell:needTarget(true)
spell:range(7)
spell:isBlockingWalls(true)
spell:vocation("Paladin", "Royal Paladin")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
