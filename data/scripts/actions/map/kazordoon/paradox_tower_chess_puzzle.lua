local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32478, y = 31903, z = 03},3537) and Game.isItemInPosition ({x = 32479, y = 31903, z = 03},3543) then 
		item:transform(2773, 1)
		item:decay()
		Game.removeItemInPosition({x = 32478, y = 31903, z = 03}, 3537)
		Game.removeItemInPosition({x = 32479, y = 31903, z = 03}, 3543)
		Game.createItem(1948, 1, {x = 32479, y = 31904, z = 03})
		return true
	elseif item:getId() == 2772 then 
		Game.sendMagicEffect({x = 32478, y = 31904, z = 03}, 3)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.removeItemInPosition({x = 32479, y = 31904, z = 03}, 1948)
		return true
	end
	return false
end

action:aid(2050)
action:register()