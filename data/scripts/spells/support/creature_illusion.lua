local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("illusion", { seconds = 200 })

spell:mana(100)
spell:level(23)
spell:isAggressive(false)
spell:hasParams(true)
spell:name("Creature Illusion")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,evo, res, ina")
spell:cooldown(1000) -- 7.72 CreatureIllusion: CheckMana(..., 1000) in magic.cc
spell:register()
