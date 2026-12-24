local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("challenge", { radius = 2 })

spell:mana(30)
spell:level(20)
spell:isPremium(true)
spell:isAggressive(true)
spell:name("Challenge")
spell:vocation("Knight", "Elite Knight")
spell:words("ex,eta, res")
spell:cooldown(1000) -- 7.72 Challenge: CheckMana(..., 1000) in magic.cc
spell:register()
