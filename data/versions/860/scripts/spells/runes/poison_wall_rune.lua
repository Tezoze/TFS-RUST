-- Poison Wall (8.60). TibiaWiki "Poison Wall" rev 307075 (2010-07-03).
-- Made with 640 mana and 3 soul at level 29; 4 charges; used from magic level 5 and
-- level 29. The rest is the 7.72 script (data/scripts/spells/runes/poison_wall_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(640)
spell:level(29)
spell:soul(3)
spell:isAggressive(false)
spell:name("Poison Wall")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, grav, pox")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3176, 4)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_EARTHDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_POISON)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_POISONFIELD_PVP)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_WALLFIELD, AREADIAGONAL_WALLFIELD))

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant, false)
end

rune:runeMagicLevel(5)
rune:runeId(3176)
rune:charges(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(29)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
