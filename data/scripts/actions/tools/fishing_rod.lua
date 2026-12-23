local action = Action()

-- The numbers and the kinds of water are in data/defs/tools.lua (`fishing`).
function action.onUse(player, item, fromPosition, target, toPosition)
	return onUseFishingRod(player, item, fromPosition, target, toPosition)
end

action:id(3483)
action:allowFarUse(true)
action:register()
