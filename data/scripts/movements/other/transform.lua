local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	-- moveuse.dat:1423/1451/1470: MoveTopRel down first, then Change the hole.
	doRelocate(position, {x = position.x, y = position.y, z = position.z + 1})
	item:transform(item.itemid + 1)
	item:decay()
	return true
end

moveevent:id(293, 475, 1066) -- grass hole, trapdoor and pitfall
moveevent:register()
