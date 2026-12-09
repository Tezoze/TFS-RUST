-- 7.72 Postman Quest (moveuse.dat:428): using TypeID 3218 shows a puff and destroys it.

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	item:getPosition():sendMagicEffect(CONST_ME_POFF)
	item:remove()
	return true
end

action:id(3218)
action:register()
