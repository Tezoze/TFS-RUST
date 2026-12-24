local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("raiseDead", { monster = "Skeleton", radius = 4 })

spell:needLearn(true)
spell:mana(500)
spell:level(30)
spell:isPremium(true)
spell:isAggressive(true) -- 7.72 InitSpells Flags & 1
spell:name("Undead Legion")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,ana, mas, mort")
spell:register()
