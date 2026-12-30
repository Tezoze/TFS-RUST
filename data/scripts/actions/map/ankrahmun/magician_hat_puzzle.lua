local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 and math.random(1, 100) <= 70 then 
		item:transform(2773, 1)
		item:decay()
		Game.removeItemsInPosition({x = item:getPosition().x - 1, y = item:getPosition().y, z = 14})
		Game.createItem(3242, 1, {x = item:getPosition().x - 1, y = item:getPosition().y, z = 14})
		doTargetCombatHealth(0, player, COMBAT_FIREDAMAGE, -200, -200)
		return true
	elseif item:getId() == 2772 then
		item:transform(2773, 1)
		item:decay()
		Game.removeItemsInPosition({x = item:getPosition().x - 1, y = item:getPosition().y, z = 14})
		Game.createItem(3595, 1, {x = 33117, y = item:getPosition().y, z = 14})
		player:setStorageValue(258, 1)
		-- moveuse.dat:169/171/173: the same two fields, then the one by this lever.
		Game.sendMagicEffect({x = 33119, y = 32762, z = 14}, 15)
		Game.sendMagicEffect({x = 33122, y = 32765, z = 14}, 15)
		Game.sendMagicEffect({x = 33117, y = item:getPosition().y, z = 14}, 15)
		return true
	elseif item:getId() == 2773 then 
		item:transform(2772, 1)
		item:decay()
		Game.removeItemsInPosition({x = item:getPosition().x - 1, y = item:getPosition().y, z = 14})
		Game.createItem(3573, 1, {x = item:getPosition().x - 1, y = item:getPosition().y, z = 14})
		return true
	end
	return false
end

action:aid(2004)
action:register()