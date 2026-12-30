local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32792, y = 31581, z = 07},1282) then 
		item:transform(2773, 1)
		item:decay()
		Game.removeItemInPosition({x = 32792, y = 31581, z = 07}, 1282)
		return true
	elseif item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		return true
	elseif item:getId() == 2773 and Game.isItemInPosition({x = 32792, y = 31581, z = 07}, 1282) then
		item:transform(2772, 1)
		item:decay()
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		doRelocate({x = 32792, y = 31581, z = 07},{x = 32792, y = 31582, z = 07})
		Game.createItem(1282, 1, {x = 32792, y = 31581, z = 07})
		return true
	end
	return false
end

action:aid(2008)
action:register()