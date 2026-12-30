local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getId() == 2773 and Game.isItemInPosition({x = 33222, y = 31671, z = 13},430) and Game.isItemInPosition ({x = 33223, y = 31671, z = 13},430) and Game.isItemInPosition ({x = 33224, y = 31671, z = 13},430) and Game.isItemInPosition ({x = 33225, y = 31671, z = 13},430) and Game.isItemInPosition ({x = 33220, y = 31659, z = 13},1772) then 
		item:transform(2772, 1)
		item:decay()
		Game.removeItemInPosition({x = 33220, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33221, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33222, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33223, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33224, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33219, y = 31659, z = 13}, 1772)
		Game.removeItemInPosition({x = 33219, y = 31657, z = 13}, 1772)
		Game.removeItemInPosition({x = 33221, y = 31657, z = 13}, 1772)
		Game.removeItemInPosition({x = 33220, y = 31661, z = 13}, 1772)
		Game.removeItemInPosition({x = 33222, y = 31661, z = 13}, 1772)
		Game.createMonster("Demon", {x = 33224, y = 31659, z = 13}, true, false, CONST_ME_TELEPORT)
		Game.createMonster("Demon", {x = 33223, y = 31659, z = 13}, true, false, CONST_ME_TELEPORT)
		Game.createMonster("Demon", {x = 33219, y = 31657, z = 13}, true, false, CONST_ME_TELEPORT)
		Game.createMonster("Demon", {x = 33221, y = 31657, z = 13}, true, false, CONST_ME_TELEPORT)
		Game.createMonster("Demon", {x = 33220, y = 31661, z = 13}, true, false, CONST_ME_TELEPORT)
		Game.createMonster("Demon", {x = 33222, y = 31661, z = 13}, true, false, CONST_ME_TELEPORT)
		doRelocate({x = 33222, y = 31671, z = 13},{x = 33219, y = 31659, z = 13})
		doRelocate({x = 33223, y = 31671, z = 13},{x = 33220, y = 31659, z = 13})
		doRelocate({x = 33224, y = 31671, z = 13},{x = 33221, y = 31659, z = 13})
		doRelocate({x = 33225, y = 31671, z = 13},{x = 33222, y = 31659, z = 13})
		Game.sendMagicEffect({x = 33219, y = 31659, z = 13}, 11)
		Game.sendMagicEffect({x = 33220, y = 31659, z = 13}, 11)
		Game.sendMagicEffect({x = 33221, y = 31659, z = 13}, 11)
		Game.sendMagicEffect({x = 33222, y = 31659, z = 13}, 11)
		return true
	end
	return false
end

action:aid(2015)
action:register()