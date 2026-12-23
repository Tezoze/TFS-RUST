local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("summon", { maxSummons = 2 })

spell:mana(0)
spell:level(25)
spell:isAggressive(true) -- 7.72 InitSpells Flags & 1
spell:hasParams(true)
spell:name("Summon Creature")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,evo, res")
spell:register()
