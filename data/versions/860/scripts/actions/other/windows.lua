-- 7.9 window shutters (Christmas 2006, docs/860/TIBIAWIKI_UPDATES_780_860.md: "Windows got
-- shutters that can be closed from inside"; TibiaWiki "Windows" rev 226215: "Sometimes
-- they're closed, sometimes not ... if they're closed you can't throw items through
-- them"). Using a window opens or closes it.
--
-- The 7.72 map has no shutter windows: these are the 8.60 ones (catalog ids, which are the
-- 8.60 client ids; the framework windows are 26435-26438, docs/860/ITEM_IDS_860.md). The
-- closed one blocks throwing in the catalog. A window counts as part of a house when its
-- square, or the square north or west of it, is a house square (the TFS 8.60 rule); then
-- only a player standing in that house may use it.

local windows = {
	[5302] = 6447, [6447] = 5302, -- white stone wall window / marble window
	[5303] = 6448, [6448] = 5303,
	[26435] = 26437, [26437] = 26435, -- framework window
	[26436] = 26438, [26438] = 26436,
	[6439] = 6441, [6441] = 6439, -- brick window
	[6440] = 6442, [6442] = 6440,
	[6443] = 6445, [6445] = 6443, -- stone window
	[6444] = 6446, [6446] = 6444,
	[6449] = 6451, [6451] = 6449, -- tree window
	[6450] = 6452, [6452] = 6450,
	[6453] = 6455, [6455] = 6453, -- sandstone window
	[6454] = 6456, [6456] = 6454,
	[6457] = 6459, [6459] = 6457, -- bamboo window
	[6458] = 6460, [6460] = 6458,
	[6461] = 6463, [6463] = 6461, -- sandstone window
	[6462] = 6464, [6464] = 6462,
	[6465] = 6467, [6467] = 6465, -- stone window
	[6466] = 6468, [6468] = 6466,
	[6469] = 6471, [6471] = 6469, -- wooden window
	[6470] = 6472, [6472] = 6470,
	[6788] = 6790, [6790] = 6788, -- fur wall window
	[6789] = 6791, [6791] = 6789,
	[7025] = 7027, [7027] = 7025, -- nordic wall window
	[7026] = 7028, [7028] = 7026,
	[7029] = 7051, [7051] = 7029, -- ice wall window
	[7030] = 7052, [7052] = 7030,
	[9347] = 9349, [9349] = 9347, -- framework window
	[9348] = 9350, [9350] = 9348,
	[9571] = 9573, [9573] = 9571, -- limestone window
	[9572] = 9574, [9574] = 9572,
}

local function houseOf(position)
	for _, offset in ipairs({ { 0, 0 }, { 0, -1 }, { -1, 0 } }) do
		local tile = Tile(Position(position.x + offset[1], position.y + offset[2], position.z))
		local house = tile and tile:getHouse()
		if house then
			return house
		end
	end
	return nil
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local other = windows[item.itemid]
	if not other then
		return false
	end
	local house = houseOf(item:getPosition())
	if house then
		local own = player:getTile()
		local inside = own and own:getHouse()
		if not inside or inside:getId() ~= house:getId() then
			return false
		end
	end
	item:transform(other)
	return true
end

for id in pairs(windows) do
	action:id(id)
end

action:register()
