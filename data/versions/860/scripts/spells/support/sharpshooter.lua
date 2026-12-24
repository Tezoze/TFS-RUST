-- Sharpshooter (8.60). TibiaWiki "Sharpshooter" rev 298512 (2010-05-19): 450 mana, level 60, premium,
-- paladins. Distance x1.5 for 10 seconds; speed -70%, no healing, support or supply spells and no
-- blocking meanwhile. Cannot be active together with Swift Foot.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("stance", { slot = "paladin", seconds = 10, distance = 50, speed = -70, noSupportSpells = true, noBlock = true })

spell:isSelfTarget(true)
spell:name("Sharpshooter")
spell:words("ut,ito, tempo, san")
spell:level(60)
spell:mana(450)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
