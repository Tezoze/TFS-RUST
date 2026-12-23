local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("levitate")

spell:mana(50)
spell:level(12)
spell:isPremium(true)
spell:isAggressive(false)
spell:hasParams(true)
spell:name("Levitate")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin", "Knight", "Elite Knight")
spell:words("ex,ani, hur")
spell:cooldown(1000) -- 7.72 MagicClimbing: CheckMana(..., 1000) in magic.cc
spell:register()
