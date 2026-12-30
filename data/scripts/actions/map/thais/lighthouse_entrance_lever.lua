local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		doRelocate({x = 32225, y = 32276, z = 08},{x = 32225, y = 32276, z = 09})
		Game.transformItemInPosition({x = 32225, y = 32276, z = 08}, 351, 369)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.transformItemInPosition({x = 32225, y = 32276, z = 08}, 369, 351)
		return true
	end
	return false
end

action:aid(2064)
action:register()