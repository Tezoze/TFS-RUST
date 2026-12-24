local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("damage", { damage = 200, variation = 50, type = COMBAT_EARTHDAMAGE, overTime = true, radius = 7, effect = CONST_ME_GREEN_RINGS })

spell:mana(600)
spell:level(50)
spell:isPremium(true)
spell:isAggressive(true)
spell:name("Poison Storm")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,evo, gran, mas, pox")
spell:register()
