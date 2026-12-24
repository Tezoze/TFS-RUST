-- 8.60 rods (replaces data/scripts/weapons/rods.lua for 8.60).
-- Level, mana and element: TibiaWiki as of 8.60 (the last revision of each page before
-- 8.61, 2010-08-23). The wiki gave the average damage; min-max is today's TibiaWiki range,
-- which has the same average. 8.1 renamed and re-elemented the 7.72 ones; 8.1 and 8.2
-- added the rest.

local weapon = Weapon(WEAPON_WAND)

weapon:level(7)
weapon:mana(2)
weapon:element("earth")
weapon:damage(8, 18)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(3066) -- Snakebite Rod (TibiaWiki revision 307300, 2010-07-03)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(13)
weapon:mana(3)
weapon:element("ice")
weapon:damage(13, 25)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(3070) -- Moonlight Rod (TibiaWiki revision 311626, 2010-07-17)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(19)
weapon:mana(5)
weapon:element("death")
weapon:damage(23, 37)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(3069) -- Necrotic Rod (TibiaWiki revision 310430, 2010-07-13)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(22)
weapon:mana(5)
weapon:element("ice")
weapon:damage(23, 37)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(8083) -- Northwind Rod (TibiaWiki revision 310025, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(26)
weapon:mana(8)
weapon:element("earth")
weapon:damage(37, 53)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(3065) -- Terra Rod (TibiaWiki revision 310424, 2010-07-13)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(33)
weapon:mana(13)
weapon:element("ice")
weapon:damage(56, 74)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(3067) -- Hailstorm Rod (TibiaWiki revision 311627, 2010-07-17)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(37)
weapon:mana(13)
weapon:element("earth")
weapon:damage(56, 74)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(8084) -- Springsprout Rod (TibiaWiki revision 310023, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(42)
weapon:mana(13)
weapon:element("death")
weapon:damage(56, 74)
weapon:vocation("Druid", true)
weapon:vocation("Elder Druid", false)

weapon:id(8082) -- Underworld Rod (TibiaWiki revision 310021, 2010-07-11)
weapon:register()
