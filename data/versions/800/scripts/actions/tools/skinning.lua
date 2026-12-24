-- 7.8 skinning (Obsidian Knife) and dusting (Blessed Wooden Stake), from 8.0 on.
-- TibiaWiki before 8.1: "Skinning" rev 121730 (2007-09-14), "Obsidian Knife" rev 128387
-- (2007-11-21), "Blessed Wooden Stake" rev 113225 (2007-07-16): the same creatures, products and
-- green / yellow sparks as at 8.60 ("Skinning" rev 265644, "Obsidian Knife" rev 321494,
-- "Blessed Wooden Stake" rev 317453).
--  * The tool is used on a body in its first decay state (the corpse a creature leaves);
--    after that the body has rotted and cannot be skinned again.
--  * Not in the first 10 seconds after death: "You can skin the body 10 seconds after its
--    death and before it starts to rot" ("Skinning" rev 121730, 2007); "Corpses can be
--    skinned starting 10 seconds after death and before the body gets in the second state
--    of decay" (rev 265644, 2009, unchanged until 2010-08-23). The body's age is its type's
--    decay time minus the time it has left; a body that is not decaying (placed by a map
--    or a test) counts as old. Too early, the use does nothing ("You cannot use this
--    object."); the wiki names no message.
--  * Success: a green spark and the product appears in the same container as the tool.
--    Failure: a yellow spark. Either way the body rots one level (its next decay state).
--  * Creatures of the 7.72 world: minotaurs (minotaur leather), lizards (lizard leather),
--    dragons (green dragon leather), dragon lords (red dragon leather), bonebeasts (hardened
--    bone), behemoths (perfect behemoth fang); with the stake, vampires (vampire dust) and
--    demons (demon dust). A boss with the same body (Demodras) is skinned like its race.
--  * Ice carving (8.0, "since the summer update" of 2007): the knife used four times in a row
--    on an ice cube carves an ice mammoth; each cut either shapes the cube one step or breaks
--    it ("Obsidian Knife" rev 128387 (2007-11) and rev 321494, "Ice Cube" rev 127271 and
--    297203, "Ice Mammoth" rev 129041: "a large chance of breaking the ice cube"). The odds
--    are "Ice Mammoth" rev 319667 (2010-08): 30%, 20%, 10%, and about 5% for the last cut.
--    The 2007 pages give no numbers, so 8.0 uses the same. Items 7441 ice cube, 7442 (a
--    head), 7444 (head with tusks), 7445 (a mammoth), 7446 ice mammoth, in both the 8.0 and
--    8.60 catalogs. The wiki names no effect: a green spark on a cut, a puff when it breaks.
-- The wiki gives no success chance ("may vary from creature to creature"); the chances below
-- (out of 100000) are TFS 8.60's (data/scripts/actions/tools/skinning.lua there).

local OBSIDIAN_KNIFE = 5908
local BLESSED_WOODEN_STAKE = 5942

local MINOTAUR_LEATHER, LIZARD_LEATHER = 5878, 5876
local GREEN_DRAGON_LEATHER, RED_DRAGON_LEATHER = 5877, 5948
local HARDENED_BONE, PERFECT_BEHEMOTH_FANG = 5925, 5893
local VAMPIRE_DUST, DEMON_DUST = 5905, 5906

-- tool -> first-state corpse -> { product, chance, next decay state (items.ron decay_to) }
local bodies = {
	[OBSIDIAN_KNIFE] = {
		[4011] = { MINOTAUR_LEATHER, 7000, 4012 }, -- dead minotaur
		[4052] = { MINOTAUR_LEATHER, 7000, 4053 }, -- dead minotaur (archer)
		[4047] = { MINOTAUR_LEATHER, 7000, 4048 }, -- dead minotaur (mage)
		[4057] = { MINOTAUR_LEATHER, 7000, 4058 }, -- dead minotaur (guard)
		[4324] = { LIZARD_LEATHER, 6000, 4325 }, -- dead lizard sentinel
		[4327] = { LIZARD_LEATHER, 6000, 4328 }, -- dead lizard snakecharmer
		[4321] = { LIZARD_LEATHER, 6000, 4322 }, -- dead lizard templar
		[4025] = { GREEN_DRAGON_LEATHER, 5000, 4026 }, -- dead dragon
		[4062] = { RED_DRAGON_LEATHER, 5000, 4063 }, -- dead dragon lord
		[4212] = { HARDENED_BONE, 6000, 4213 }, -- slain bonebeast
		[4112] = { PERFECT_BEHEMOTH_FANG, 10000, 4113 }, -- dead behemoth
	},
	[BLESSED_WOODEN_STAKE] = {
		[4137] = { VAMPIRE_DUST, 6000, 4138 }, -- slain vampire
		[4097] = { DEMON_DUST, 3000, 4098 }, -- slain demon
	},
}

local action = Action()

-- ice cube stage -> { chance in percent, next stage }
local ICE_CUTS = {
	[7441] = { 30, 7442 }, -- ice cube -> a rough head
	[7442] = { 20, 7444 }, -- -> a head with tusks
	[7444] = { 10, 7445 }, -- -> a mammoth
	[7445] = { 5, 7446 }, -- -> ice mammoth
}

-- Seconds after death before a body can be skinned or dusted.
local FRESH_BODY_MS = 10000

local function useOnPosition(player, toPosition)
	if toPosition.x == 0xFFFF then
		return player:getPosition()
	end
	return toPosition
end

local function tooFresh(target)
	local total = ItemType(target.itemid):getDuration() * 1000
	local left = target:getAttribute(ITEM_ATTRIBUTE_DURATION)
	return total > 0 and left > 0 and total - left < FRESH_BODY_MS
end

local function carveIce(player, target, toPosition)
	local cut = ICE_CUTS[target.itemid]
	local pos = useOnPosition(player, toPosition)
	if math.random(1, 100) <= cut[1] then
		target:transform(cut[2])
		pos:sendMagicEffect(CONST_ME_MAGIC_GREEN)
	else
		target:remove()
		pos:sendMagicEffect(CONST_ME_POFF)
	end
	return true
end

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	if item.itemid == OBSIDIAN_KNIFE and target and target.itemid and ICE_CUTS[target.itemid] then
		return carveIce(player, target, toPosition)
	end
	local body = target and target.itemid and bodies[item.itemid][target.itemid]
	if not body or tooFresh(target) then
		return false
	end
	local pos = useOnPosition(player, toPosition)
	if math.random(1, 100000) <= body[2] then
		local parent = item:getParent()
		local added = parent and (parent:isContainer() or parent:isPlayer()) and parent:addItem(body[1], 1)
		if not added then
			Game.createItem(body[1], 1, player:getPosition())
		end
		pos:sendMagicEffect(CONST_ME_MAGIC_GREEN)
	else
		pos:sendMagicEffect(CONST_ME_BLOCKHIT)
	end
	-- The body rots one level.
	target:transform(body[3])
	target:decay()
	return true
end

action:id(OBSIDIAN_KNIFE)
action:id(BLESSED_WOODEN_STAKE)
action:register()
