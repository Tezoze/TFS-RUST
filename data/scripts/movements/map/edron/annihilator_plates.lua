-- The four Annihilator plates light up while a player stands on them
-- (7.72 moveuse.dat, Annihilator: Change 431 -> 430, and back on step-off).
-- The lever checks all four are lit.
local plates = {
	{x = 33222, y = 31671, z = 13},
	{x = 33223, y = 31671, z = 13},
	{x = 33224, y = 31671, z = 13},
	{x = 33225, y = 31671, z = 13},
}

local function isPlate(position)
	for _, plate in ipairs(plates) do
		if position.x == plate.x and position.y == plate.y and position.z == plate.z then
			return true
		end
	end
	return false
end

local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and isPlate(position) then
		item:transform(430)
	end
	return true
end

moveevent:id(431)
moveevent:register()

moveevent = MoveEvent()

function moveevent.onStepOut(creature, item, position, fromPosition)
	if creature:isPlayer() and isPlate(position) then
		item:transform(431)
	end
	return true
end

moveevent:id(430)
moveevent:register()
