-- 7.9 Rookgaard trade channel (TibiaWiki `Updates/7.9` rev 128289, `Trade Channel` rev 120522
-- and `Channels` rev 117261, all 2007; `Trade-Rookgaard Channel` rev 276609 and `Channels` rev
-- 296717, 2010): only for characters without a vocation, senior tutors and above; one message
-- every two minutes. The id is this server's choice (own channels skip it).
local channel = Channel(8, "Trade-Rookgaard")

function channel.canJoin(player)
	if player:getAccountType() >= ACCOUNT_TYPE_SENIORTUTOR then
		return true
	end
	local vocation = player:getVocation()
	return vocation == nil or vocation:getId() == VOCATION_NONE
end

local muted = Condition(CONDITION_CHANNELMUTEDTICKS, CONDITIONID_DEFAULT)
muted:setParameter(CONDITION_PARAM_SUBID, 8)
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

	if player:getCondition(CONDITION_CHANNELMUTEDTICKS, CONDITIONID_DEFAULT, 8) then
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
