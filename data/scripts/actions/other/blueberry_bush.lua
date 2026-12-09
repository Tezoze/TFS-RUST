local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	item:transform(3700)
	item:decay()
	-- moveuse.dat:40: three separate Create(Obj1, 3588) calls, one blueberry each.
	for _ = 1, 3 do
		Game.createItem(3588, 1, fromPosition)
	end
	return true
end

action:id(3699)
action:register()
