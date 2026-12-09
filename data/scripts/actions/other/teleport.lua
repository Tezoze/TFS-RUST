local items = {
	435, 1948, 1968,
}

local upFloorIds = {
	1948, 1968
}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	-- 7.72 `MoveRel(User, Obj1, [0,1,-1])` up a ladder or rope spot, `[0,0,1]` down a
	-- grate (moveuse.dat:444, 450, 451): a plain `Move` of the user (`moveuse.cc:1333-1341`),
	-- sent as a creature move with no PZ-lock cancel.
	local dest = Position(fromPosition.x, fromPosition.y, fromPosition.z)
	if table.contains(upFloorIds, item.itemid) then
		dest.y = dest.y + 1
		dest.z = dest.z - 1
	else
		dest.z = dest.z + 1
	end
	player:teleportTo(dest, true)
	return true
end

for _, id in ipairs(items) do
	action:id(id)
end

action:register()
