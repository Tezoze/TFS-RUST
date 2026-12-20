-- 8.60 construction kits: the 7.72 furniture packages plus the kits 7.9-8.5 added
-- (furniture shops sell them in 8.60, docs/860/NPC_TRADES_860.md). Replaces
-- data/scripts/actions/other/construction_kits.lua on 8.60.
--
-- TibiaWiki "Furniture Package" rev 136978 (2008-01-03): "Click 'Use' on the furniture
-- package, and it will turn into the item ... once turned into furniture, you can't pick
-- the item up anymore ... if you try to open these big furniture packages in your backpack
-- or depot you will cause 'sparks' ... You can only open packages inside houses."
-- "Furniture" rev 170660: furniture is bought as a package and used to unpack it.
-- No 8.60 page names a way to pack furniture again (wrapping is not an 8.60 feature).
--
-- Kit -> furniture: the kit's own description in the 8.60 catalog ("Use it in your house
-- to construct an armor rack"); the id of a rotatable piece is its first facing (TFS 8.60
-- items.xml `wrapableto`, used for the pairing only).

local constructionKits = {
	-- 7.72 furniture packages (data/scripts/actions/other/construction_kits.lua)
	[2775] = 2374, [2776] = 2378, [2777] = 2360, [2778] = 2382, [2779] = 2366,
	[2780] = 2418, [2781] = 2422, [2782] = 2319, [2783] = 2316, [2784] = 12799,
	[2785] = 2314, [2786] = 2347, [2787] = 2348, [2788] = 2350, [2789] = 2433,
	[2790] = 2441, [2791] = 2449, [2792] = 2524, [2793] = 2523, [2794] = 2483,
	[2795] = 2465, [2796] = 2976, [2797] = 2979, [2798] = 2934, [2799] = 3485,
	[2800] = 2998, [2801] = 2445, [2802] = 2025, [2803] = 2029, [2804] = 2030,
	[2805] = 2904, [2806] = 3513, [2807] = 2959, [2808] = 2963, [2809] = 2426,
	[2810] = 2352, [2811] = 2982, [2812] = 2986, [5086] = 5046, [5087] = 5055,
	[5088] = 5056,
	-- 7.9-8.5 kits ("Armor Rack" rev 309451, "Weapon Rack" rev 309495, "Oven" rev 204287,
	-- "Bookcase" rev 309447, "Chimney" rev 309452, "Crystal Table" rev 210959,
	-- "Lizard Weapon Rack" rev 274718, "Dragon Throne" rev 274919, "Snowman Package"
	-- rev 279742: "Use it in your house to reveal a snowman")
	[6114] = 6111, -- armor rack kit -> armor rack (rotates 6111/6112)
	[6115] = 6109, -- weapon rack kit -> weapon rack (6109/6110)
	[6371] = 6356, -- oven kit -> oven (unlit; rotates through 6356-6362)
	[6372] = 6367, -- bookcase kit -> bookcase (6367-6370)
	[7864] = 7860, -- chimney kit -> chimney (7860/7862)
	[9061] = 9062, -- crystal table kit -> crystal table
	[10207] = 10208, -- snowman package -> snowman
	[10209] = 10210, -- lizard weapon rack kit -> lizard weapon rack (10210/10211)
	[10216] = 10212, -- dragon statue kit -> dragon statue (10212/10214)
	[10288] = 10286, -- dragon throne kit -> dragon throne (10286/10287)
}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local kit = constructionKits[item.itemid]
	if not kit then
		return false
	end

	local tile = Tile(item:getPosition())
	if tile and tile:getHouse() then
		item:transform(kit)
		fromPosition:sendMagicEffect(CONST_ME_POFF)
	else
		item:getPosition():sendMagicEffect(CONST_ME_BLOCKHIT)
	end
	return true
end

for id in pairs(constructionKits) do
	action:id(id)
end

action:register()
