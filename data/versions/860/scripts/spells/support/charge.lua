-- Charge (8.60). TibiaWiki "Charge" rev 277939 (2010-01-19): +90% speed for 5 seconds, 100 mana,
-- level 25, premium, knights.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("haste", { speed = 90, seconds = 5, offset = 0 })

spell:isSelfTarget(true)
spell:name("Charge")
spell:words("ut,ani, tempo, hur")
spell:level(25)
spell:mana(100)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
