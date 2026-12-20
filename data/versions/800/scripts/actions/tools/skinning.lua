-- 7.8 skinning (Obsidian Knife) and dusting (Blessed Wooden Stake), from 8.0 on.
-- TibiaWiki before 8.1: "Skinning" rev 121730 (2007-09-14), "Obsidian Knife" rev 128387
-- (2007-11-21), "Blessed Wooden Stake" rev 113225 (2007-07-16): the same creatures, products and
-- green / yellow sparks as at 8.60 ("Skinning" rev 265644, "Obsidian Knife" rev 321494,
-- "Blessed Wooden Stake" rev 317453). The 2007 page says a body can be skinned "10 seconds
-- after its death and before it starts to rot"; the first 10 seconds are not modelled.
--  * The tool is used on a body in its first decay state (the corpse a creature leaves);
--    after that the body has rotted and cannot be skinned again.
--  * Success: a green spark and the product appears in the same container as the tool.
--    Failure: a yellow spark. Either way the body rots one level (its next decay state).
--  * Creatures of the 7.72 world: minotaurs (minotaur leather), lizards (lizard leather),
--    dragons (green dragon leather), dragon lords (red dragon leather), bonebeasts (hardened
--    bone), behemoths (perfect behemoth fang); with the stake, vampires (vampire dust) and
--    demons (demon dust). A boss with the same body (Demodras) is skinned like its race.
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

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local body = target and target.itemid and bodies[item.itemid][target.itemid]
	if not body then
		return false
	end
	local pos = toPosition
	if pos.x == 0xFFFF then
		pos = player:getPosition()
	end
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
