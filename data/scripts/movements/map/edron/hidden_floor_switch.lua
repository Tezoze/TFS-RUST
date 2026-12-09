-- 7.72 "Dungeon Floor Secret" (moveuse.dat:926, 1850): a player on the floor at
-- 33368,31757,11 opens the floor to the north (355 -> 386); leaving closes it again.

local hole = {x = 33368, y = 31756, z = 11}

local stepIn = MoveEvent()

function stepIn.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() then
		Game.transformItemInPosition(hole, 355, 386)
	end
end

stepIn:aid(3124)
stepIn:register()

local stepOut = MoveEvent()

function stepOut.onStepOut(creature, item, position, fromPosition)
	if creature:isPlayer() then
		Game.transformItemInPosition(hole, 386, 355)
	end
end

stepOut:aid(3124)
stepOut:register()
