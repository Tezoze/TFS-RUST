local spell = Spell(SPELL_INSTANT)

spell:mana(120)
spell:level(17)
spell:soul(2)
spell:isAggressive(false)
spell:name("Destroy Field")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:words("ad,ito, grav")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3148, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("destroyField")

rune:runeMagicLevel(3)
rune:runeId(3148)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(false) -- 7.72 spell 30 Flags = 0 (magic.cc:4710)
rune:register()
