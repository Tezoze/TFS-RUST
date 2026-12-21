-- Berserk (8.0, Summer Update 2007: a flat mana cost, damage from the weapon and skill instead of
-- magic level). Level 35, 120 mana, premium knights: TibiaWiki "Berserk" rev 120110 (2007-08-29);
-- 8.60 has 115 mana (data/versions/860). The 2007 page has no formula ("at skill level 100 and with
-- a 50 attack weapon, this spell causes between 120-240 damage approximately", the minimum half the
-- maximum), so this is the 8.60 one (TibiaWiki "Formulae" rev 322095 (2010-08-22)), which gives
-- 95-245 there at level 100: (skill + attack) * 0.5 + level / 5 to (skill + attack) * 1.5 + level / 5.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITAREA)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUARE1X1))

function onGetFormulaValues(player, skill, attack, factor)
	local levelBonus = math.floor(player:getLevel() / 5)
	local base = skill + attack
	return -(base * 0.5 + levelBonus), -(base * 1.5 + levelBonus)
end

combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetFormulaValues")

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Berserk")
spell:words("ex,ori")
spell:level(35)
spell:mana(120) -- the spoken cost is formulas.magic.berserk.mana (data/formulas/800.lua)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Knight", "Elite Knight")
spell:register()
