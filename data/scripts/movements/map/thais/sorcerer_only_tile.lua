local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and (creature:getPlayer():getVocation():getId() == 1 or creature:getPlayer():getVocation():getId() == 5) then 
		item:transform(453, 1)
		item:decay()
	else
		-- moveuse.dat:1417/1419: MoveTop to the guild door, effect 13 on both fields.
		local here = item:getPosition()
		local dest = {x = 32308, y = 32267, z = 7}
		doRelocate(here, dest)
		Game.sendMagicEffect(here, 13)
		Game.sendMagicEffect(dest, 13)
	end
end

moveevent:aid(3117)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onStepOut(creature, item, position, fromPosition)
	item:transform(452, 1)
	item:decay()
end

moveevent:aid(3117)
moveevent:register()