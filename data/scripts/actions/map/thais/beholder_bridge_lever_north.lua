local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		Game.transformItemInPosition({x = 32414, y = 32252, z = 10}, 2772, 2773)
		Game.transformItemInPosition({x = 32417, y = 32254, z = 10}, 2772, 2773) -- its place on map750
		doRelocate({x = 32411, y = 32231, z = 10},{x = 32412, y = 32231, z = 10})
		doRelocate({x = 32410, y = 32231, z = 10},{x = 32412, y = 32231, z = 10})
		doRelocate({x = 32411, y = 32232, z = 10},{x = 32412, y = 32232, z = 10})
		doRelocate({x = 32410, y = 32232, z = 10},{x = 32412, y = 32232, z = 10})
		Game.transformItemInPosition({x = 32411, y = 32231, z = 10}, 1771, 622)
		Game.transformItemInPosition({x = 32410, y = 32231, z = 10}, 1771, 622)
		Game.transformItemInPosition({x = 32411, y = 32232, z = 10}, 1771, 622)
		Game.transformItemInPosition({x = 32410, y = 32232, z = 10}, 1771, 622)
		Game.createItem(4788, 1, {x = 32410, y = 32231, z = 10})
		Game.createItem(4788, 1, {x = 32410, y = 32232, z = 10}) 
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.transformItemInPosition({x = 32414, y = 32252, z = 10}, 2773, 2772)
		Game.transformItemInPosition({x = 32417, y = 32254, z = 10}, 2773, 2772) -- its place on map750
		Game.transformItemInPosition({x = 32411, y = 32231, z = 10}, 622, 1771)
		Game.transformItemInPosition({x = 32411, y = 32232, z = 10}, 622, 1771)
		Game.transformItemInPosition({x = 32410, y = 32231, z = 10}, 622, 1771)
		Game.transformItemInPosition({x = 32410, y = 32232, z = 10}, 622, 1771)
		Game.removeItemInPosition({x = 32410, y = 32231, z = 10}, 4788)
		Game.removeItemInPosition({x = 32410, y = 32232, z = 10}, 4788)
		return true
	end
	return false
end

action:aid(2061)
action:register()