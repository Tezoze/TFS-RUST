-- Sandstone walls in the crypts open while anything stands on them (7.72 moveuse.dat,
-- Ankrahmun Crypts: Collision 478 -> 479, 480 -> 481; Separation back when empty).
local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if item:getId() == 478 then
		item:transform(479, 1)
		item:decay()
	elseif item:getId() == 480 then
		item:transform(481, 1)
		item:decay()
	end
end

moveevent:id(478, 480)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onStepOut(creature, item, position, fromPosition)
	-- 7.72 only closes the wall when nothing else is left on it: the wall and the
	-- creature leaving it (CountObjects = 2).
	local tile = Tile(position)
	if tile and tile:getThingCount() > 2 then
		return true
	end
	if item:getId() == 479 then
		item:transform(478, 1)
		item:decay()
	elseif item:getId() == 481 then
		item:transform(480, 1)
		item:decay()
	end
end

moveevent:id(479, 481)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onAddItem(item, tileitem, position)
	if tileitem:getId() == 478 then
		tileitem:transform(479, 1)
		tileitem:decay()
	elseif tileitem:getId() == 480 then
		tileitem:transform(481, 1)
		tileitem:decay()
	end
end

moveevent:id(478, 480)
moveevent:tileItem(true)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onRemoveItem(item, tileitem, position)
	local tile = Tile(position)
	if tile and tile:getThingCount() > 1 then
		return true
	end
	if tileitem:getId() == 479 then
		tileitem:transform(478, 1)
		tileitem:decay()
	elseif tileitem:getId() == 481 then
		tileitem:transform(480, 1)
		tileitem:decay()
	end
end

moveevent:id(479, 481)
moveevent:tileItem(true)
moveevent:register()