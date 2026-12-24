-- 8.1 enchanting: small gems charged at the holy shrines, and the charged gems used on weapons.
-- Sources: TibiaWiki as it was before 2010-08-23.
--  * "Enchanting" rev 275262 (2009-12-27): druids charge sapphires (ice) and emeralds (earth),
--    sorcerers rubies (fire) and amethysts (energy); premium, level 30 or higher; it always costs
--    300 mana and 2 soul points, and the mana counts towards the magic level like a spell.
--    Only one element can be on a weapon at a time.
--  * "Holy Shrines" rev 264379 (2009-10-07): the gem is used on the shrine of its element (ice,
--    earth, fire, energy shrine); the gem is gone once the weapon's charges are spent.
--  * The enchantable weapons are the 15 pages with "enchantable = yes" (Spike Sword rev 277401,
--    Relic Sword 277419, Mystic Blade 277415, Blacksteel Sword 226872, Dragon Slayer 303061,
--    Barbarian Axe 260679, Knight Axe 285422, Heroic Axe 286045, Headchopper 291092, War Axe
--    317080, Clerical Mace 281957, Crystal Mace 281958, Cranial Basher 281973, Orcish Maul
--    220782, War Hammer 282000). "when first enchanted it has 1000 charges" (Fiery Spike Sword
--    rev 277425, Earth Spike Sword 277424, Energy Spike Sword 277427). The enchanted ids, their
--    attack and element damage and the plain weapon they turn back into are the 860 catalog's.
--  * "Rainbow Shield" rev 308696 (2010-07-07): enchantable, each enchant lasts 15 minutes
--    (catalog duration 900, then back to the plain shield): fire gives the fiery, ice the icy,
--    energy the sparking and earth the terran rainbow shield.
-- The wiki names no message for a vocation, level or account that may not charge a gem; this
-- answers "Sorry, not possible." like any refused use. The effects are TFS 8.60's (the wiki
-- has none): holy damage on the charger, green sparkles on the weapon.

local MANA, SOUL, LEVEL = 300, 2, 30
local WEAPON_CHARGES = 1000
local SORCERER, DRUID = 1, 2

local FIRE, ICE, EARTH, ENERGY = 1, 2, 3, 4

-- small gem -> what charging it needs and gives
local gems = {
	[3030] = { element = FIRE, vocation = SORCERER, charged = 20676, shrines = { 20146, 20147, 20148, 20149 } }, -- small ruby
	[3029] = { element = ICE, vocation = DRUID, charged = 20675, shrines = { 20150, 20151, 20152, 20153 } }, -- small sapphire
	[3032] = { element = EARTH, vocation = DRUID, charged = 20677, shrines = { 20158, 20159, 20160, 20161 } }, -- small emerald
	[3033] = { element = ENERGY, vocation = SORCERER, charged = 20678, shrines = { 20154, 20155, 20156, 20157 } }, -- small amethyst
}

-- charged gem -> element
local charged = {
	[20676] = FIRE, -- small enchanted ruby
	[20675] = ICE, -- small enchanted sapphire
	[20677] = EARTH, -- small enchanted emerald
	[20678] = ENERGY, -- small enchanted amethyst
}

-- plain weapon -> { fiery, icy, earth, energy }
local weapons = {
	[3271] = { 20660, 20679, 20779, 20794 }, -- spike sword
	[7383] = { 20661, 20680, 20780, 20795 }, -- relic sword
	[7384] = { 20662, 20681, 20781, 20796 }, -- mystic blade
	[7406] = { 20663, 20682, 20782, 20797 }, -- blacksteel sword
	[7402] = { 20664, 20683, 20783, 20798 }, -- dragon slayer
	[3317] = { 20665, 20684, 20784, 20801 }, -- barbarian axe
	[3318] = { 20666, 20685, 20785, 20802 }, -- knight axe
	[7389] = { 20667, 20686, 20786, 20803 }, -- heroic axe
	[7380] = { 20668, 20687, 20787, 20804 }, -- headchopper
	[3342] = { 20669, 20688, 20788, 20805 }, -- war axe
	[3311] = { 20670, 20689, 20789, 20806 }, -- clerical mace
	[3333] = { 20671, 20690, 20790, 20807 }, -- crystal mace
	[7415] = { 20672, 20691, 20791, 20808 }, -- cranial basher
	[7392] = { 20673, 20692, 20792, 20809 }, -- orcish maul
	[3279] = { 20674, 20693, 20793, 20810 }, -- war hammer
}

-- rainbow shield -> { fiery, icy, terran, sparking }, by the element order above
local RAINBOW_SHIELD = 8077
local rainbow = { 8078, 8079, 8081, 8080 }

local function baseVocation(id)
	if id > 4 then
		return id - 4
	end
	return id
end

local function contains(list, value)
	for _, v in ipairs(list) do
		if v == value then
			return true
		end
	end
	return false
end

local function chargeGem(player, item, gem)
	local vocation = player:getVocation()
	local base = vocation and baseVocation(vocation:getId()) or 0
	if base ~= gem.vocation or player:getLevel() < LEVEL or not player:isPremium() then
		player:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
		return true
	end
	if player:getMana() < MANA then
		player:sendCancelMessage(RETURNVALUE_NOTENOUGHMANA)
		return true
	end
	if player:getSoul() < SOUL then
		player:sendCancelMessage(RETURNVALUE_NOTENOUGHSOUL)
		return true
	end
	player:addMana(-MANA)
	player:addSoul(-SOUL)
	player:addManaSpent(MANA)
	if item:getCount() > 1 then
		item:remove(1)
		player:addItem(gem.charged, 1, true)
	else
		item:transform(gem.charged, 1)
	end
	player:getPosition():sendMagicEffect(CONST_ME_HOLYDAMAGE)
	return true
end

local function enchantWeapon(item, element, target)
	local id = target.itemid
	if id == RAINBOW_SHIELD then
		target:transform(rainbow[element])
		target:decay()
	elseif weapons[id] then
		target:transform(weapons[id][element], WEAPON_CHARGES)
	else
		return false
	end
	target:getPosition():sendMagicEffect(CONST_ME_MAGIC_GREEN)
	item:remove(1)
	return true
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	if type(target) ~= "userdata" or not target.itemid then
		return false
	end
	local gem = gems[item:getId()]
	if gem then
		if not contains(gem.shrines, target.itemid) then
			return false
		end
		return chargeGem(player, item, gem)
	end
	local element = charged[item:getId()]
	if element then
		return enchantWeapon(item, element, target)
	end
	return false
end

for id in pairs(gems) do
	action:id(id)
end
for id in pairs(charged) do
	action:id(id)
end
action:register()
