-- 7.4 Haste (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("haste", { speed = 30, seconds = 33 })

spell:isSelfTarget(true)
spell:mana(60)
spell:magicLevel(4)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Haste")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin", "Knight", "Elite knight")
spell:words("ut,ani, hur")
spell:cooldown(1000) -- 7.72 MagicGoStrength: CheckMana(..., 1000) in magic.cc
spell:register()
