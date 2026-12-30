local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 then 
		Game.removeItemInPosition({x = 32649, y = 32923, z = 08}, 1822)
		Game.transformItemInPosition({x = 32649, y = 32923, z = 08}, 351, 385)
		Game.transformItemInPosition({x = 32652, y = 32922, z = 08}, 2772, 2773)
		return true
	elseif item:getId() == 2773 then 
		Game.transformItemInPosition({x = 32649, y = 32923, z = 08}, 385, 351)
		Game.createItem(1822, 1, {x = 32649, y = 32923, z = 08})
		Game.transformItemInPosition({x = 32652, y = 32922, z = 08}, 2773, 2772)
		return true
	end
	return false
end

action:aid(2042)
action:register()