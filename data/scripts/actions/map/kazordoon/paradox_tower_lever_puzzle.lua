local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32476, y = 31900, z = 06},2773) and Game.isItemInPosition ({x = 32477, y = 31900, z = 06},2773) and Game.isItemInPosition ({x = 32478, y = 31900, z = 06},2772) and Game.isItemInPosition ({x = 32479, y = 31900, z = 06},2772) and Game.isItemInPosition ({x = 32480, y = 31900, z = 06},2773) and Game.isItemInPosition ({x = 32481, y = 31900, z = 06}, 2772) then 
		item:transform(2773, 1)
		item:decay()
		Game.createItem(1948, 1, {x = 32476, y = 31904, z = 06})
		return true
	elseif item:getId() == 2772 then
		Game.sendMagicEffect({x = 32479, y = 31905, z = 06}, 3)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.removeItemInPosition({x = 32476, y = 31904, z = 06}, 1948)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.removeItemInPosition({x = 32476, y = 31904, z = 06}, 1948)
		return true
	end
	return false
end

action:aid(2048)
action:register()