local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("haste", { speed = 70, seconds = 22 })

spell:isSelfTarget(true)
spell:mana(100)
spell:level(20)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Strong Haste")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,ani, gran, hur")
spell:cooldown(1000) -- 7.72 MagicGoStrength: CheckMana(..., 1000) in magic.cc
spell:register()
