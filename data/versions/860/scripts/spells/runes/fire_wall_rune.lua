-- Fire Wall (8.60). TibiaWiki "Fire Wall" rev 307068 (2010-07-03).
-- Made with 780 mana and 4 soul at level 33; 4 charges; used from magic level 6 and
-- level 33. The rest is the 7.72 script (data/scripts/spells/runes/fire_wall_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(780)
spell:level(33)
spell:soul(4)
spell:isAggressive(false)
spell:name("Fire Wall")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, grav, flam")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3190, 4)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_FIREDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_FIRE)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_FIREFIELD_PVP_FULL)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_WALLFIELD, AREADIAGONAL_WALLFIELD))

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant, false)
end

rune:runeMagicLevel(6)
rune:runeId(3190)
rune:charges(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(33)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
