-- Magic Wall (8.60). TibiaWiki "Magic Wall" rev 321141 (2010-08-16).
-- Made with 750 mana and 5 soul at level 32; 3 charges; used from magic level 9 and
-- level 32. The rest is the 7.72 script (data/scripts/spells/runes/magic_wall_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(750)
spell:level(32)
spell:soul(5)
spell:isAggressive(false)
spell:name("Magic Wall")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, tera")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3180, 3)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "magicwall" })

rune:runeMagicLevel(9)
rune:runeId(3180)
rune:charges(3)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true, true)
rune:isAggressive(true)
rune:level(32)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
