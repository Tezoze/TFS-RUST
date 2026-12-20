-- Bed modification kits (TibiaWiki "Bed Modification Kit" rev 271735, 2009-12-11): "This
-- item can be used on a bed (note: it can't be used on cots, straw mats or hammocks) to
-- give it a different colour. They come in four colours: red, green, yellow, and blue."
-- The kit is used up and both halves of the bed change. Only a free bed in a house.
--
-- Ids are the 8.60 catalog's (docs/860/ITEM_IDS_860.md): each colour is a north-south and
-- a west-east bed, first half then second half. The blue kit gives the plain bed (TFS 8.60
-- pairing; the wiki shows four colours and the plain bed is the fourth).

local beds = {
	[20831] = { { 20734, 20735 }, { 20736, 20737 } }, -- green
	[20832] = { { 20742, 20743 }, { 20744, 20745 } }, -- yellow
	[20833] = { { 20738, 20739 }, { 20740, 20741 } }, -- red
	[20834] = { { 2487, 2488 }, { 2493, 2494 } }, -- blue (the plain bed)
}

-- bed half -> { orientation (1 north-south, 2 west-east), half (1 or 2) }
local halves = {}
for _, colour in pairs(beds) do
	for orientation, pair in ipairs(colour) do
		halves[pair[1]] = { orientation, 1 }
		halves[pair[2]] = { orientation, 2 }
	end
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local colour = beds[item.itemid]
	if not colour or type(target) ~= "userdata" or not target:isItem() then
		return false
	end
	local half = halves[target.itemid]
	local tile = Tile(toPosition)
	if not half or not tile or not tile:getHouse() then
		return false
	end
	local orientation, which = half[1], half[2]
	local pair = colour[orientation]
	if target.itemid == pair[which] then
		return false -- already this colour
	end
	local step = which == 1 and 1 or -1
	local otherPosition = Position(toPosition.x, toPosition.y, toPosition.z)
	if orientation == 1 then
		otherPosition.y = otherPosition.y + step
	else
		otherPosition.x = otherPosition.x + step
	end
	local otherTile = Tile(otherPosition)
	local other
	if otherTile then
		for _, piece in ipairs(otherTile:getItems() or {}) do
			local info = halves[piece.itemid]
			if info and info[1] == orientation and info[2] ~= which then
				other = piece
				break
			end
		end
	end
	if not other then
		return false
	end
	target:transform(pair[which])
	other:transform(pair[3 - which])
	toPosition:sendMagicEffect(CONST_ME_POFF)
	otherPosition:sendMagicEffect(CONST_ME_POFF)
	item:remove()
	return true
end

for id in pairs(beds) do
	action:id(id)
end

action:register()
