-- 7.9 (TibiaWiki `Updates/7.9` rev 128289, 2007, and rev 257208; `Trade Channel` rev 120522,
-- 2007; `Advertising Channel` rev 281260, then called "Trade"): the Trade channel is for
-- characters with a vocation; characters without one use Trade-Rookgaard. Senior tutors and
-- above can open both.
local channel = Channel(5, "Trade")

function channel.canJoin(player)
	if player:getAccountType() >= ACCOUNT_TYPE_SENIORTUTOR then
		return true
	end
	local vocation = player:getVocation()
	return vocation ~= nil and vocation:getId() ~= VOCATION_NONE
end

local muted = Condition(CONDITION_CHANNELMUTEDTICKS, CONDITIONID_DEFAULT)
muted:setParameter(CONDITION_PARAM_SUBID, 5)
muted:setParameter(CONDITION_PARAM_TICKS, 120000)

function channel.onSpeak(player, type, message)
	if player:getAccountType() >= ACCOUNT_TYPE_GAMEMASTER then
		if type == TALKTYPE_CHANNEL_Y then
			return TALKTYPE_CHANNEL_O
		end
		return true
	end

	if player:getLevel() == 1 then
		player:sendCancelMessage("You may not speak into channels as long as you are on level 1.")
		return false
	end

	if player:getCondition(CONDITION_CHANNELMUTEDTICKS, CONDITIONID_DEFAULT, 5) then
	    player:sendCancelMessage("You may only place one offer in two minutes.")
	    return false
	end
	player:addCondition(muted)

	if type == TALKTYPE_CHANNEL_O then
		if player:getAccountType() < ACCOUNT_TYPE_GAMEMASTER then
			type = TALKTYPE_CHANNEL_Y
		end
	elseif type == TALKTYPE_CHANNEL_R1 then
		if not player:hasFlag(PlayerFlag_CanTalkRedChannel) then
			type = TALKTYPE_CHANNEL_Y
		end
	end
	return type
end

channel:register()
