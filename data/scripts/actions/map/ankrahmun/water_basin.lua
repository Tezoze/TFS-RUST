local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if player:getStorageValue(287) == 1 then
		player:setStorageValue(287, 2)
		 -- moveuse.dat:406/407 CreateOnMap: the field west of the basin used.
		 local pos = item:getPosition()
		 Game.createItem(3233, 1, {x = pos.x - 1, y = pos.y, z = pos.z})
		 Game.sendMagicEffect(item:getPosition(), 2)
		return true
	end
	return false
end

action:aid(2067)
action:register()