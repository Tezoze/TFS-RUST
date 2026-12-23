-- 7.4 Animate Dead (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(300)
spell:magicLevel(7)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:isAggressive(false)
spell:name("Animate Dead")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,ana, mort")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3203, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("raiseDead", { monster = "Skeleton" })

rune:runeMagicLevel(4)
rune:runeId(3203)
rune:charges(2)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true, true)
rune:isAggressive(true) -- 7.72 spell 83 Flags = 3 (magic.cc:5063)
rune:register()
