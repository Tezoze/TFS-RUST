local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("cancelInvisibility", { radius = 4 })

spell:mana(200)
spell:level(26)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Cancel Invisibility")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ex,ana, ina")
spell:cooldown(1000) -- 7.72 CancelInvisibility: CheckMana(..., 1000) in magic.cc
spell:register()
