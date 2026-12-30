local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and Game.isItemInPosition({x = 32864, y = 32556, z = 11}, 1563) then
		item:transform(2773, 1)
		item:decay()
		Game.sendMagicEffect({x = 32864, y = 32556, z = 11}, 14)
		Game.removeItemInPosition({x = 32864, y = 32556, z = 11}, 1563)
		return true
	elseif item:getId() == 2772 and not Game.isItemInPosition({x = 32864, y = 32556, z = 11}, 1563) then
		Game.sendTextEffect(item:getPosition(), "The lever won't budge", 1)
		return true
	elseif item:getId() == 2773 and not Game.isItemInPosition({x = 32864, y = 32556, z = 11}, 1563) then
		item:transform(2772, 1)
		item:decay()
		doRelocate({x = 32864, y = 32556, z = 11},{x = 32864, y = 32557, z = 11})
		Game.sendMagicEffect({x = 32864, y = 32556, z = 11}, 14)
		Game.createItem(1563, 1, {x = 32864, y = 32556, z = 11})
		return true
	elseif item:getId() == 2773 then
		Game.sendTextEffect(item:getPosition(), "The lever won't budge", 1)
		return true
	end
	return false
end

action:aid(2006)
action:register()