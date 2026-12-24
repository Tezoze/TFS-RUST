-- 7.4 Heal Friend (docs/740.md): the 7.72 file with 7.4 requirements and costs.
-- 7.72 `HealFriend` (magic.cc): the target by name, on the same floor within 7x5.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("healFriend", { heal = 120, variation = 40 })

spell:mana(70)
spell:magicLevel(7)
spell:isPremium(true)
spell:isAggressive(false)
spell:hasPlayerNameParam(true)
spell:hasParams(true)
spell:needTarget(true)
spell:name("Heal Friend")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,ura, sio")
spell:cooldown(1000) -- 7.72 HealFriend: CheckMana(..., 1000) in magic.cc
spell:register()
