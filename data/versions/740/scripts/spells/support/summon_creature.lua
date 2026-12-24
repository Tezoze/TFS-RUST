-- 7.4 Summon Creature (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("summon", { maxSummons = 2 })

spell:mana(0)
spell:magicLevel(16)
spell:isAggressive(true) -- 7.72 InitSpells Flags & 1
spell:hasParams(true)
spell:name("Summon Creature")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,evo, res")
spell:register()
