local spell = Spell(SPELL_INSTANT)

spell:mana(750)
spell:level(32)
spell:soul(5)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Magic Wall")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,evo, grav, tera")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3180, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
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
rune:register()
