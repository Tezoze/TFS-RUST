local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32790, y = 31594, z = 07},1772) then 
		item:transform(2773, 1)
		item:decay()
		Game.removeItemInPosition({x = 32790, y = 31594, z = 07}, 1772)
		return true
	elseif item:getId() == 2772 then
		-- moveuse.dat:197: the lever still moves when the stone is gone.
		item:transform(2773, 1)
		item:decay()
		return true
	elseif item:getId() == 2773 and Game.isItemInPosition({x = 32790, y = 31594, z = 07}, 1772) then
		item:transform(2772, 1)
		item:decay()
		return true
	elseif item:getId() == 2773 then
		item:transform(2772, 1)
		item:decay()
		doRelocate({x = 32790, y = 31594, z = 07},{x = 32790, y = 31595, z = 07})
		Game.createItem(1772, 1, {x = 32790, y = 31594, z = 07})
		return true
	end
	return false
end

action:aid(2007)
action:register()