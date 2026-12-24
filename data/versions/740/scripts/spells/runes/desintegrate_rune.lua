-- 7.4 Desintegrate (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(8)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:isAggressive(false)
spell:name("Desintegrate")
spell:vocation("Druid", "Elder Druid", "Paladin", "Royal Paladin", "Sorcerer", "Master Sorcerer")
spell:words("ad,ito, tera")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3197, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("desintegrate")

rune:runeMagicLevel(4)
rune:runeId(3197)
rune:charges(3)
-- 7.72 runes are all DistUse (objects.srv 3197); CleanupField itself throws OUTOFRANGE
-- beyond one field (magic.cc:1347).
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:cooldownSpellTime(false)
rune:isAggressive(true)
rune:register()
