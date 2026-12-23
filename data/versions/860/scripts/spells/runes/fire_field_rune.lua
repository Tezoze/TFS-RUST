-- Fire Field (8.60). TibiaWiki "Fire Field" rev 315306 (2010-07-31).
-- Made with 240 mana and 1 soul at level 15; 3 charges; used from magic level 1 and
-- level 15. The rest is the 7.72 script (data/scripts/spells/runes/fire_field_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(240)
spell:level(15)
spell:soul(1)
spell:isAggressive(false)
spell:name("Fire Field")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3188, 3)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "fire" })

rune:runeMagicLevel(1)
rune:runeId(3188)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(15)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
