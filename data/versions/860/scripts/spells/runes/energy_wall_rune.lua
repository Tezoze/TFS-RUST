-- Energy Wall (8.60). TibiaWiki "Energy Wall" rev 307064 (2010-07-03).
-- Made with 1000 mana and 5 soul at level 41; 4 charges; used from magic level 9 and
-- level 41. The rest is the 7.72 script (data/scripts/spells/runes/energy_wall_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(1000)
spell:level(41)
spell:soul(5)
spell:isAggressive(false)
spell:name("Energy Wall")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, grav, vis")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3166, 4)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_ENERGY)
combat:setParameter(COMBAT_PARAM_CREATEITEM, ITEM_ENERGYFIELD_PVP)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setArea(createCombatArea(AREA_WALLFIELD, AREADIAGONAL_WALLFIELD))

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant, false)
end

rune:runeMagicLevel(9)
rune:runeId(3166)
rune:charges(4)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(41)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
