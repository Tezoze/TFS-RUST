-- Fierce Berserk (8.0, Summer Update 2007). Level 70, 340 mana, premium knights: TibiaWiki
-- "Fierce Berserk" rev 119880 (2007-08-27), unchanged at 8.60 (rev 283666, 2010-03-05).
-- Damage: the 2007 page has no formula ("2.5 times more than exori", about 480 on average at skill
-- 100 and attack 50), so this is the 8.60 one (TibiaWiki "Formulae" rev 322095 (2010-08-22)):
-- (skill + attack * 2) * 1.1 + level / 5 to (skill + attack * 2) * 3 + level / 5.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITAREA)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUARE1X1))

function onGetFormulaValues(player, skill, attack, factor)
	local levelBonus = math.floor(player:getLevel() / 5)
	local base = skill + attack * 2
	return -(base * 1.1 + levelBonus), -(base * 3 + levelBonus)
end

combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Fierce Berserk")
spell:words("ex,ori, gran")
spell:level(70)
spell:mana(340)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Knight", "Elite Knight")
if CLIENT_VERSION >= 810 then
	spell:group(1) -- 8.1 attack group
	spell:groupCooldown(2000)
end
spell:register()
