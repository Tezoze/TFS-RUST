local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("magicRope")

spell:isSelfTarget(true)
spell:mana(20)
spell:level(9)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Magic Rope")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Knight", "Elite Knight", "Paladin", "Royal Paladin")
spell:words("ex,ani, tera")
spell:cooldown(1000) -- 7.72 MagicRope: CheckMana(..., 1000) in magic.cc
spell:register()
