-- 7.4 distance weapons (docs/740.md): the 7.72 file, except that spears never break and the
-- other thrown weapons break on every throw, hit or miss.

local weapon = Weapon(WEAPON_DISTANCE)

weapon:action("move")
weapon:id(1781) -- Small stone
weapon:breakChance(100)
weapon:register()

local weapon = Weapon(WEAPON_DISTANCE)

weapon:action("removecount")
weapon:id(2992) -- Snowball
weapon:register()

local weapon = Weapon(WEAPON_DISTANCE)

weapon:action("move")
weapon:id(3277) -- Spear
weapon:breakChance(0)
weapon:register()

local weapon = Weapon(WEAPON_DISTANCE)

weapon:action("move")
weapon:id(3287) -- Throwing Star
weapon:breakChance(100)
weapon:register()

local weapon = Weapon(WEAPON_DISTANCE)

weapon:action("move")
weapon:id(3298) -- Throwing Knife
weapon:breakChance(100)
weapon:register()

local weapon = Weapon(WEAPON_AMMO)

weapon:action("removecount")
weapon:id(3446) -- Bolt
weapon:register()

local weapon = Weapon(WEAPON_AMMO)

weapon:action("removecount")
weapon:id(3447) -- Arrow
weapon:register()

local weapon = Weapon(WEAPON_AMMO)

weapon:action("removecount")
weapon:id(3450) -- Power Bolt
weapon:register()
