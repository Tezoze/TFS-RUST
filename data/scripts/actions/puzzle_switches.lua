-- This script converts a switch/lever with the action ID 2081 into a lever that cannot be moved
-- that will turn back into its original ID after decaying (puzzle related)

-- 7.72 puzzle lever 2566 (moveuse.dat: Use 2566 -> Change(Obj1,2567,0); 2567 expires back
-- to 2566 after 240 s; Use 2567 -> Description(Obj1,User), "It doesn't move.").

local pulled = {[2772] = 2773, [2566] = 2567}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	local to = pulled[item:getId()]
	if to then
		item:transform(to, 1)
		item:decay()
	elseif item:getId() == 2567 then
		player:sendTextMessage(MESSAGE_INFO_DESCR, "It doesn't move.")
	else
		player:sendTextMessage(MESSAGE_STATUS_SMALL, "It doesn't move.")
	end
	return true
end

action:aid(actionIds.puzzleSwitch)
action:id(2566, 2567)
action:register()