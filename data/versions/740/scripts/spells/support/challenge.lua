-- 7.4 Challenge (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("challenge", { radius = 2 })

spell:mana(90)
spell:magicLevel(4)
spell:isPremium(true)
spell:isAggressive(true)
spell:name("Challenge")
spell:vocation("Knight", "Elite Knight")
spell:words("ex,eta, res")
spell:cooldown(1000) -- 7.72 Challenge: CheckMana(..., 1000) in magic.cc
spell:register()
