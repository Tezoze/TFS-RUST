-- Chameleon (8.60). TibiaWiki "Chameleon" rev 307060 (2010-07-03).
-- Made with 600 mana and 2 soul at level 27; 1 charge; used from magic level 4 and
-- level 27. The rest is the 7.72 script (data/scripts/spells/runes/chameleon_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(2)
spell:isAggressive(false)
spell:name("Chameleon")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, ina")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3178, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("chameleon", { seconds = 200 })

rune:runeMagicLevel(4)
rune:runeId(3178)
rune:charges(1)
rune:allowFarUse(true)
rune:isSelfTarget(true)
rune:isBlocking(true)
rune:isAggressive(false)
rune:level(27)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
