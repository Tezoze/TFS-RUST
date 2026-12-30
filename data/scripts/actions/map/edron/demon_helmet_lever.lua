local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 then
		item:transform(2773, 1)
		item:decay()
		Game.removeItemInPosition({x = 33314, y = 31592, z = 15}, 1842)
		doRelocate({x = 33316, y = 31591, z = 15},{x = 33317, y = 31591, z = 15})
		Game.createItem(1949, 1, {x = 33316, y = 31591, z = 15})
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		doRelocate({x = 33314, y = 31592, z = 15},{x = 33315, y = 31592, z = 15})
		Game.createItem(1842, 1, {x = 33314, y = 31592, z = 15})
		Game.removeItemInPosition({x = 33316, y = 31591, z = 15}, 1949)
		return true
	end
	return false
end

action:aid(2012)
action:register()