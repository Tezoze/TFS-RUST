-- Protector (8.60). TibiaWiki "Protector" rev 264550 (2009-10-10): 200 mana, level 55, premium, knights.
-- Shielding to 220% for 10 seconds; no attacks and no spells meanwhile. Cannot be active together
-- with Blood Rage.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("stance", { slot = "knight", seconds = 10, shielding = 120, noAttack = true, noSpells = true })

spell:isSelfTarget(true)
spell:name("Protector")
spell:words("ut,amo, tempo")
spell:level(55)
spell:mana(200)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
