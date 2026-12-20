-- Berserk (8.60). TibiaWiki "Berserk" rev 277963 (2010-01-19).
-- Damage (TibiaWiki "Formulae" rev 322095 (2010-08-22)): (skill + attack) * 0.5 + level / 5 to (skill + attack) * 1.5 + level / 5.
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
spell:mana(115)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Knight", "Elite Knight")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
