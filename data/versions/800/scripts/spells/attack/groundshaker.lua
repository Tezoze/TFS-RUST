-- Groundshaker (8.0). Level 33, 160 mana, premium knights, a 36 square area around the caster:
-- TibiaWiki "Groundshaker" rev 120119 (2007-08-29), unchanged at 8.60 (rev 280622, 2010-02-15).
-- Damage: the 2007 page has no formula, so this is the 8.60 one (TibiaWiki "Formulae" rev 322095
-- (2010-08-22)): 0.5 * (skill + attack) + level / 5 to 1.1 * (skill + attack) + level / 5.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_GROUNDSHAKER)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))

function onGetFormulaValues(player, skill, attack, factor)
	local levelBonus = math.floor(player:getLevel() / 5)
	local base = skill + attack
	return -(base * 0.5 + levelBonus), -(base * 1.1 + levelBonus)
end

combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Groundshaker")
spell:words("ex,ori, mas")
spell:level(33)
spell:mana(160)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Knight", "Elite Knight")
if CLIENT_VERSION >= 810 then
	spell:group(1) -- 8.1 attack group
	spell:groupCooldown(2000)
end
spell:register()
