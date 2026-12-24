-- Whirlwind Throw (8.0). Level 15, 40 mana, premium knights, needs a target, range 5: TibiaWiki
-- "Whirlwind Throw" rev 129162 (2007-11-30), unchanged at 8.60 (rev 283888, 2010-03-06).
-- Damage: the 2007 page has no formula, so this is the 8.60 one (TibiaWiki "Formulae" rev 322095
-- (2010-08-22)): (skill + attack) / 3 + level / 5 to skill + attack + level / 5.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_WHIRLWINDSWORD)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

function onGetFormulaValues(player, skill, attack, factor)
	local levelBonus = math.floor(player:getLevel() / 5)
	local base = skill + attack
	return -(base / 3 + levelBonus), -(base + levelBonus)
end

combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Whirlwind Throw")
spell:words("ex,ori, hur")
spell:level(15)
spell:mana(40)
spell:isPremium(true)
spell:isAggressive(true)
spell:needTarget(true)
spell:range(5)
spell:isBlockingWalls(true)
spell:vocation("Knight", "Elite Knight")
if CLIENT_VERSION >= 810 then
	spell:group(1) -- 8.1 attack group
	spell:groupCooldown(2000)
end
spell:register()
