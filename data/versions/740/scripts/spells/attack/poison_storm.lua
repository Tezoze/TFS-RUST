-- 7.4 Poison Storm (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("damage", { damage = 200, variation = 50, type = COMBAT_EARTHDAMAGE, overTime = true, radius = 7, effect = CONST_ME_GREEN_RINGS })

spell:mana(600)
spell:magicLevel(28)
spell:isPremium(true)
spell:isAggressive(true)
spell:name("Poison Storm")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,evo, gran, mas, pox")
spell:register()
