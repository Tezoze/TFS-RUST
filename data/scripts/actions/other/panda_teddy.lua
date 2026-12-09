-- 772 Fun TypeID 5080 (`moveuse.dat:33`): Text(Obj1, "Hug me ^^", 1), an anonymous
-- line spoken at the toy (`moveuse.cc` Text).

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	Game.sendTextEffect(item:getPosition(), "Hug me ^^", 1)
	return true
end

action:id(5080)
action:register()
