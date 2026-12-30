local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32483, y = 31633, z = 09}, 385) then
		item:transform(2773, 1)
		item:decay()
		return true
	elseif item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		Game.transformItemInPosition({x = 32483, y = 31633, z = 09}, 355, 385)
		return true
	elseif item:getId() == 2773 then
		item:transform(2772, 1)
		item:decay()
		return true
	end
	return false
end

action:aid(2016)
action:register()