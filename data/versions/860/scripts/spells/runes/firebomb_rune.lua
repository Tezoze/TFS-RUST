-- Fire Bomb (8.60). TibiaWiki "Fire Bomb" rev 307066 (2010-07-03).
-- Made with 600 mana and 4 soul at level 27; 2 charges; used from magic level 5 and
-- level 27. The rest is the 7.72 script (data/scripts/spells/runes/firebomb_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(4)
spell:isAggressive(false)
spell:name("Fire Bomb")
spell:id(17) -- the number NPCs teach it by
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3192, 2)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "fire", radius = 2 })

rune:runeMagicLevel(5)
rune:runeId(3192)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(27)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
