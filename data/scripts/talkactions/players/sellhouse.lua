local talkaction = TalkAction("!sellhouse")

function talkaction.onSay(player, words, param)
	-- `config.lua` `houseCommands`; off by default, as 7.72 houses are auctioned.
	if not configManager.getBoolean(configKeys.HOUSE_COMMANDS) then
		player:sendTextMessage(MESSAGE_INFO_DESCR, "Selling houses in game is currently disabled.")
		return false
	end

	local tradePartner = Player(param)
	if not tradePartner or tradePartner == player then
		player:sendCancelMessage("Trade player not found.")
		return false
	end

	local house = player:getTile():getHouse()
	if not house then
		player:sendCancelMessage("You must stand in your house to initiate the trade.")
		return false
	end

	local returnValue = house:startTrade(player, tradePartner)
	if returnValue ~= RETURNVALUE_NOERROR then
		player:sendCancelMessage(returnValue)
	end
	return false
end

talkaction:separator(" ")
talkaction:register()