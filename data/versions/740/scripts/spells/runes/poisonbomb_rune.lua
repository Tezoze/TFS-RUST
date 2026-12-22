-- 7.4 Poisonbomb (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(130)
spell:magicLevel(8)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Poisonbomb")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,evo, mas, pox")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3173, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_POISON)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_POISONFIELD_PVP)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_SQUARE1X1))

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant, false)
end

rune:runeMagicLevel(4)
rune:runeId(3173)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:register()
