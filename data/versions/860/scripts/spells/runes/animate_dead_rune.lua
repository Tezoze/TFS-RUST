-- Animate Dead (8.60). TibiaWiki "Animate Dead" rev 306924 (2010-07-02): druids and sorcerers.
-- Made with 600 mana and 5 soul at level 27; 1 charge; used from magic level 4 and
-- level 27. The rest is the 7.72 script (data/scripts/spells/runes/animate_dead_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(5)
spell:isAggressive(false)
spell:name("Animate Dead")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,ana, mort")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3203, 1)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("raiseDead", { monster = "Skeleton" })

rune:runeMagicLevel(4)
rune:runeId(3203)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true, true)
rune:isAggressive(true) -- 7.72 spell 83 Flags = 3 (magic.cc:5063)
rune:level(27)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
