-- Poison Bomb (8.60). TibiaWiki "Poison Bomb" rev 311792 (2010-07-18): druids only.
-- Made with 520 mana and 2 soul at level 25; 2 charges; used from magic level 4 and
-- level 25. The rest is the 7.72 script (data/scripts/spells/runes/poisonbomb_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(520)
spell:level(25)
spell:soul(2)
spell:isAggressive(false)
spell:name("Poison Bomb")
spell:id(91) -- the number NPCs teach it by
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, mas, pox")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3173, 2)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("field", { field = "poison", radius = 2 })

rune:runeMagicLevel(4)
rune:runeId(3173)
rune:charges(2)
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isPzLock(true)
rune:level(25)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
