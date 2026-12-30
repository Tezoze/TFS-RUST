local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2772 then 
		item:transform(2773, 1)
		item:decay()
		Game.createItem(2471, 1, {x = 32479, y = 31901, z = 05})
		Game.createItem(2122, 1, {x = 32479, y = 31892, z = 03})
		return true
	elseif item:getId() == 2773 then
		-- moveuse.dat:344: nothing happens as long as the energy field is there.
		if not Game.isItemInPosition({x = 32479, y = 31892, z = 03}, 2122) then
			item:transform(2772, 1)
			item:decay()
		end
		return true
	end
	return false
end

action:aid(2047)
action:register()