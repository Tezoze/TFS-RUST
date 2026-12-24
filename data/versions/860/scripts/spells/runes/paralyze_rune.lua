-- Paralyse (8.60). TibiaWiki "Paralyse" rev 313834 (2010-07-25).
-- Made with 1400 mana and 3 soul at level 54; 1 charge; used from magic level 18 and
-- level 54. The rest is the 7.72 script (data/scripts/spells/runes/paralyze_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(1400)
spell:level(54)
spell:soul(3)
spell:isAggressive(false)
spell:name("Paralyse")
spell:id(54) -- the number NPCs teach it by
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ana, ani")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3165, 1)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("paralyze", { speed = 101, seconds = 11, soul = 3 })

rune:runeMagicLevel(18)
rune:runeId(3165)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:mana(spell:mana())
rune:vocation("Druid", "Elder Druid")
rune:level(54)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
