-- 7.72 levers that the map gives no action id (moveuse.dat "Levers"), found by position.
-- A lever with an action or unique id runs its own script first; any other lever at a
-- position not listed here is "You cannot use this object.", as with no matching rule.

local function key(x, y, z)
	return x * 0x100000 + y * 0x10 + z
end

local function flip(item)
	item:transform(item:getId() == 2772 and 2773 or 2772)
	return true
end

local levers = {
	-- Ankrahmun Crypts (moveuse.dat:167, 176).
	[key(33145, 32865, 9)] = {[2772] = flip, [2773] = flip},
	-- Black Pyramid sequence levers (moveuse.dat:192-195, 200-203).
	[key(32805, 31584, 1)] = {[2772] = flip, [2773] = flip},
	[key(32804, 31584, 1)] = {[2772] = flip, [2773] = flip},
	[key(32803, 31584, 1)] = {[2772] = flip, [2773] = flip},
	[key(32802, 31584, 1)] = {[2772] = flip, [2773] = flip},
	-- Kazordoon (moveuse.dat:294): only pulls back.
	[key(32636, 31881, 7)] = {[2773] = flip},
	-- Paradox Tower lever puzzle row (moveuse.dat:331-353).
	[key(32476, 31900, 6)] = {[2772] = flip, [2773] = flip},
	[key(32477, 31900, 6)] = {[2772] = flip, [2773] = flip},
	[key(32478, 31900, 6)] = {[2772] = flip, [2773] = flip},
	[key(32479, 31900, 6)] = {[2772] = flip, [2773] = flip},
	[key(32480, 31900, 6)] = {[2772] = flip, [2773] = flip},
	[key(32481, 31900, 6)] = {[2772] = flip, [2773] = flip},
	-- Thais north dungeon (moveuse.dat:393): only pulls back, closing the bridge.
	[key(32527, 32271, 10)] = {[2773] = function(item)
		item:transform(2772)
		doRelocate({x = 32518, y = 32267, z = 10}, {x = 32518, y = 32268, z = 10})
		doRelocate({x = 32517, y = 32267, z = 10}, {x = 32517, y = 32268, z = 10})
		Game.transformItemInPosition({x = 32518, y = 32267, z = 10}, 1771, 622)
		Game.transformItemInPosition({x = 32517, y = 32267, z = 10}, 1771, 622)
		return true
	end},
}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	local pos = item:getPosition()
	local lever = levers[key(pos.x, pos.y, pos.z)]
	local use = lever and lever[item:getId()]
	if not use then
		return false
	end
	return use(item)
end

action:id(2772, 2773)
action:register()
