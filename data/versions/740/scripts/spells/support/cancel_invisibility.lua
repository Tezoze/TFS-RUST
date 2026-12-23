-- 7.4 Cancel Invisibility (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("cancelInvisibility", { radius = 4 })

spell:mana(200)
spell:magicLevel(12)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Cancel Invisibility")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ex,ana, ina")
spell:cooldown(1000) -- 7.72 CancelInvisibility: CheckMana(..., 1000) in magic.cc
spell:register()
