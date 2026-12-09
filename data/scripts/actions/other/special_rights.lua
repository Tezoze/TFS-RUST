-- 7.72 gamemaster-only uses (moveuse.dat:432-441, "Special Rights"): only a player with
-- the SPECIAL_MOVEUSE right (a group with access) can open these; anyone else gets
-- "You cannot use this object." as no rule matches.

local function change(to)
	return function(player, item)
		item:transform(to)
	end
end

-- `MoveTopRel(Obj1, [0,0,1])`: what lies on the opened hatch falls a floor.
local function openHatch(to, effect)
	return function(player, item)
		item:transform(to)
		local pos = item:getPosition()
		if effect then
			pos:sendMagicEffect(effect)
		end
		doRelocate(pos, Position(pos.x, pos.y, pos.z + 1))
	end
end

-- `MoveRel(User, Obj1, [0,1,-1])`: up through the hole.
local function climb(player, item)
	local pos = item:getPosition()
	player:teleportTo(Position(pos.x, pos.y + 1, pos.z - 1), true)
end

local uses = {
	[372] = change(394),
	[386] = climb,
	[593] = openHatch(594),
	[421] = climb,
	[606] = openHatch(607),
	[608] = openHatch(609),
	[614] = openHatch(615, CONST_ME_POFF),
	[3653] = function(player, item)
		item:transform(3651)
		Game.createItem(3605, 1, item:getPosition())
	end,
	[3696] = change(3695),
	[3702] = change(3701),
}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if not player:getGroup():getAccess() then
		return false
	end
	uses[item:getId()](player, item)
	return true
end

for id in pairs(uses) do
	action:id(id)
end

action:register()
