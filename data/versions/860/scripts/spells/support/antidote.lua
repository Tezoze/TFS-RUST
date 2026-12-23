-- Cure Poison (8.60). TibiaWiki "Cure Poison" rev 270283 (2009-12-04): 30 mana, level 10, free, all
-- vocations. Same spell as the 7.72 Antidote under its 8.60 name.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_POISON)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:isSelfTarget(true)
spell:name("Cure Poison")
spell:id(29) -- the number NPCs teach it by
spell:words("ex,ana, pox")
spell:level(10)
spell:mana(30)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin", "Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
