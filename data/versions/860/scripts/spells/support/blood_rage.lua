-- Blood Rage (8.60). TibiaWiki "Blood Rage" rev 263001 (2009-09-17): 290 mana, level 60, premium, knights.
-- The melee skill of the weapon in hand (fist without one) +35% for 10 seconds. Cannot be active
-- together with Protector.
local spell = Spell(SPELL_INSTANT)

-- The rules and their numbers: docs/SPELLS.md.
spell:rule("stance", { slot = "knight", seconds = 10, weaponSkill = 35 })

spell:isSelfTarget(true)
spell:name("Blood Rage")
spell:words("ut,ito, tempo")
spell:level(60)
spell:mana(290)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Knight", "Elite Knight")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
