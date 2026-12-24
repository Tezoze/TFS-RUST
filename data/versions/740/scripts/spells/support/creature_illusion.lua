-- 7.4 Creature Illusion (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("illusion", { seconds = 200 })

spell:mana(100)
spell:magicLevel(10)
spell:isAggressive(false)
spell:hasParams(true)
spell:name("Creature Illusion")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ut,evo, res, ina")
spell:cooldown(1000) -- 7.72 CreatureIllusion: CheckMana(..., 1000) in magic.cc
spell:register()
