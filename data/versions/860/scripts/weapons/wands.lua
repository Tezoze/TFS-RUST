-- 8.60 wands (replaces data/scripts/weapons/wands.lua for 8.60).
-- Level, mana and element: TibiaWiki as of 8.60 (the last revision of each page before
-- 8.61, 2010-08-23). The wiki gave the average damage; min-max is today's TibiaWiki range,
-- which has the same average. 8.1 renamed and re-elemented the 7.72 ones; 8.1 and 8.2
-- added the rest.

local weapon = Weapon(WEAPON_WAND)

weapon:level(7)
weapon:mana(2)
weapon:element("energy")
weapon:damage(8, 18)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(3074) -- Wand of Vortex (TibiaWiki revision 307094, 2010-07-03)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(13)
weapon:mana(3)
weapon:element("fire")
weapon:damage(13, 25)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(3075) -- Wand of Dragonbreath (TibiaWiki revision 310042, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(19)
weapon:mana(5)
weapon:element("death")
weapon:damage(23, 37)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(3072) -- Wand of Decay (TibiaWiki revision 310044, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(22)
weapon:mana(5)
weapon:element("fire")
weapon:damage(23, 37)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(8093) -- Wand of Draconia (TibiaWiki revision 310043, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(26)
weapon:mana(8)
weapon:element("energy")
weapon:damage(37, 53)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(3073) -- Wand of Cosmic Energy (TibiaWiki revision 310436, 2010-07-13)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(33)
weapon:mana(13)
weapon:element("fire")
weapon:damage(56, 74)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(3071) -- Wand of Inferno (TibiaWiki revision 310041, 2010-07-11)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(37)
weapon:mana(13)
weapon:element("energy")
weapon:damage(56, 74)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(8092) -- Wand of Starstorm (TibiaWiki revision 310426, 2010-07-13)
weapon:register()

local weapon = Weapon(WEAPON_WAND)

weapon:level(42)
weapon:mana(13)
weapon:element("death")
weapon:damage(56, 74)
weapon:vocation("Sorcerer", true)
weapon:vocation("Master Sorcerer", false)

weapon:id(8094) -- Wand of Voodoo (TibiaWiki revision 310039, 2010-07-11)
weapon:register()
