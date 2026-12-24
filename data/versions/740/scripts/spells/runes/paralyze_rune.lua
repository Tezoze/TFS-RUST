-- 7.4 Paralyze (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(900)
spell:magicLevel(35)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Paralyze")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ana, ani")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3165, 1)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("paralyze", { speed = 101, seconds = 11 })

rune:runeMagicLevel(18)
rune:runeId(3165)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:cooldownSpellTime(false)
rune:mana(spell:mana())
rune:vocation("Druid", "Elder Druid")
rune:register()
