-- Energy Bomb (8.60). TibiaWiki "Energy Bomb" rev 307048 (2010-07-03).
-- Made with 880 mana and 5 soul at level 37; 2 charges; used from magic level 10 and
-- level 37. The rest is the 7.72 script (data/scripts/spells/runes/energybomb_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(880)
spell:level(37)
spell:soul(5)
spell:isAggressive(false)
spell:name("Energy Bomb")
spell:id(55) -- the number NPCs teach it by
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,evo, mas, vis")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3149, 2)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "energy", radius = 2 })

rune:runeMagicLevel(10)
rune:runeId(3149)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(37)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
