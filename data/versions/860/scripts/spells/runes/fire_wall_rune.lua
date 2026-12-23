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
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3190, 4)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "fire", wall = 2 })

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
