-- Challenge (8.60). TibiaWiki "Challenge" rev 279803 (2010-02-06): 30 mana, level 20, premium,
-- elite knights only (it needs the promotion).
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("challenge", { radius = 2 })

spell:name("Challenge")
spell:words("ex,eta, res")
spell:level(20)
spell:mana(30)
spell:isPremium(true)
spell:isAggressive(true)
spell:vocation("Elite Knight")
spell:group(1) -- 8.1 attack group
spell:groupCooldown(2000)
spell:register()
