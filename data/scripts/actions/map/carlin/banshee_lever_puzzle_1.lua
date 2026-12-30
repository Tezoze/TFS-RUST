local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32313, y = 31975, z = 13}, 1998) then
		item:transform(2773, 1)
		item:decay()
		Game.transformItemInPosition({x = 32313, y = 31975, z = 13}, 1998, 1996)
		return true
	elseif item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		return true
	elseif item:getId() == 2773 and Game.isItemInPosition({x = 32313, y = 31975, z = 13}, 1996) then
		item:transform(2772, 1)
		item:decay()
		Game.transformItemInPosition({x = 32313, y = 31975, z = 13}, 1996, 1998)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		return true
	end
	return false
end

action:aid(2019)
action:register()