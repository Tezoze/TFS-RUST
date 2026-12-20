-- 8.1 swimming. TibiaWiki "Swimming" rev 318404 (2010-08-06): swimming "puts out fire,
-- neutralizes electricity, cleanses poison, clears the senses (dazzled), counteracts curses,
-- soothes frostbite, revives a drunk as well as clearing other Special Conditions"; the water is
-- a protection zone that cannot be entered when skulled or after attacking or killing someone.
-- The other negative special conditions of "Special Conditions" rev 246343 (2009-06-29) that a
-- swimmer can have are slowed (paralyze); drowning only happens under water.
-- In the water the character shows as a swimmer: outfit 267, a 1x1, one-layer, always-animated
-- outfit in the 8.60 Tibia.dat (TFS's swimming outfit). It replaces any illusion and ends
-- invisibility, so nobody swims invisible or disguised; it ends when the player leaves the
-- water.
-- Swimming water: the walkable sea water of the 8.60 client, ids 629-634 (ground speed 200,
-- catalog 20629-20634); the protection zone is the map's tile flag, the engine already keeps a
-- player with a protection zone block out of it.

local SWIM_WATER = { 20629, 20630, 20631, 20632, 20633, 20634 }
local SWIMMER = 267

local cleansed = {
	CONDITION_FIRE, CONDITION_ENERGY, CONDITION_POISON, CONDITION_DAZZLED, CONDITION_CURSED,
	CONDITION_FREEZING, CONDITION_DRUNK, CONDITION_PARALYZE, CONDITION_INVISIBLE, CONDITION_OUTFIT,
}

local swimmer = Condition(CONDITION_OUTFIT)
swimmer:setTicks(-1)
swimmer:setOutfit({ lookType = SWIMMER })

local stepIn = MoveEvent()

function stepIn.onStepIn(creature, item, position, fromPosition)
	local player = creature:getPlayer()
	if not player then
		return true
	end
	local skull = player:getSkull()
	if skull == SKULL_WHITE or skull == SKULL_RED or skull == SKULL_BLACK then
		player:teleportTo(fromPosition, true)
		player:sendCancelMessage(RETURNVALUE_PLAYERISPZLOCKED)
		return true
	end
	for _, condition in ipairs(cleansed) do
		player:removeCondition(condition)
	end
	player:addCondition(swimmer)
	return true
end

for _, id in ipairs(SWIM_WATER) do
	stepIn:id(id)
end
stepIn:register()

local stepOut = MoveEvent()

-- Step-off rules run before the creature leaves (7.72 `Separation`), so the next tile is not
-- known here: the swimmer outfit ends on every step out and the next swimming tile puts it
-- back. Both changes go out in the same tick as the step.
function stepOut.onStepOut(creature, item, position, fromPosition)
	local player = creature:getPlayer()
	if player then
		player:removeCondition(CONDITION_OUTFIT)
	end
	return true
end

for _, id in ipairs(SWIM_WATER) do
	stepOut:id(id)
end
stepOut:register()
