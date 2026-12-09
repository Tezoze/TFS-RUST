-- Venore depot trapdoors: a player drops straight down to the floor below
-- (7.72 moveuse.dat, Venore: MoveTop(Obj1,[x,y,z+1]), EffectOnMap(tile,13)).
local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() then
		doRelocate(position, {x = position.x, y = position.y, z = position.z + 1})
		Game.sendMagicEffect(position, 13)
	end
end

moveevent:aid(3118)
moveevent:register()
