local talkaction = TalkAction("!leavehouse")

function talkaction.onSay(player, words, param)
	-- `config.lua` `houseCommands`; off by default, as 7.72 houses are auctioned.
	if not configManager.getBoolean(configKeys.HOUSE_COMMANDS) then
		player:sendTextMessage(MESSAGE_INFO_DESCR, "Leaving houses in game is currently disabled.")
		return false
	end

	local position = player:getPosition()
	local tile = Tile(position)
	local house = tile and tile:getHouse()
	if not house then
		player:sendCancelMessage("You are not inside a house.")
		position:sendMagicEffect(CONST_ME_POFF)
		return false
	end

	if house:getOwnerGuid() ~= player:getGuid() then
		player:sendCancelMessage("You are not the owner of this house.")
		position:sendMagicEffect(CONST_ME_POFF)
		return false
	end

	house:setOwnerGuid(0)
	player:sendTextMessage(MESSAGE_INFO_DESCR, "You have successfully left your house.")
	position:sendMagicEffect(CONST_ME_POFF)
	return false
end

talkaction:register()