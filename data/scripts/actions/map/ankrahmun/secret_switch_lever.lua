local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2774 and Game.isItemInPosition({x = 33151, y = 32866, z = 08},1345) then 
		Game.removeItemInPosition({x = 33151, y = 32866, z = 08}, 1345)
		Game.sendMagicEffect({x = 33151, y = 32862, z = 07}, 14)
		return true
	elseif item:getId() == 2774 then 
		Game.sendMagicEffect({x = 33151, y = 32862, z = 07}, 3)
		return true
	end
	return false
end

action:aid(2043)
action:register()