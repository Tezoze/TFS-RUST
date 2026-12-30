local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32090, y = 32148, z = 09},2772) and Game.isItemInPosition ({x = 32092, y = 32148, z = 09},2772) and Game.isItemInPosition ({x = 32094, y = 32148, z = 09},2772) and Game.isItemInPosition ({x = 32088, y = 32148, z = 09},2772) then 
		item:transform(2773, 1)
		item:decay()
		Game.removeItemInPosition({x = 32092, y = 32149, z = 10}, 1282)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		doRelocate({x = 32092, y = 32149, z = 10},{x = 32092, y = 32150, z = 10})
		Game.createItem(1282, 1, {x = 32092, y = 32149, z = 10})
		return true
	end

	return false
end

action:aid(2058)
action:register()