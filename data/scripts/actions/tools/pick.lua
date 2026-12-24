-- Destroyable stone: percent chance to break it, and the damage taken on a miss.
local STONE_BREAK_CHANCE = 40
local STONE_MISS_DAMAGE = -50

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if not target:isItem() then
		return false
	end
	
	if target:getActionId() == actionIds.destroyableStone then
		if math.random(1, 100) <= STONE_BREAK_CHANCE then
			target:remove()
			toPosition:sendMagicEffect(3)
		else
			doTargetCombatHealth(0, player, COMBAT_PHYSICALDAMAGE, STONE_MISS_DAMAGE, STONE_MISS_DAMAGE)
			toPosition:sendMagicEffect(3)
		end
		return true
	end
	
	return onUsePick(player, item, fromPosition, target, toPosition)
end

action:id(3456)
action:register()