local creatureevent = CreatureEvent("PlayerLogin")

function creatureevent.onLogin(player)
	-- 7.72 `TPlayer::TPlayer` (crplayer.cc:210-221): one TALK_LOGIN_MESSAGE, then the
	-- outfit window on a first login. The 7.72 text says "Tibia"; the server name stands in.
	local serverName = configManager.getString(configKeys.SERVER_NAME)
	local lastLogin = player:getLastLoginSaved()
	if lastLogin > 0 then
		player:sendTextMessage(MESSAGE_EVENT_DEFAULT, string.format("Your last visit in %s: %s.", serverName, os.date("%d. %b %Y %X %Z", lastLogin)))
	else
		player:sendTextMessage(MESSAGE_EVENT_DEFAULT, "Welcome to " .. serverName .. "! Please choose your outfit.")
		player:sendOutfitWindow()
	end

	-- Apply NPC promotion storage; native `premiumPromotion` gates perks (no login demotion).
	local isPromoted = player:getStorageValue(PlayerStorageKeys.promotion)
	if isPromoted == 1 then
		local vocation = player:getVocation()
		local promotion = vocation:getPromotion()
		local premiumGated = configManager.getBoolean(configKeys.PREMIUM_PROMOTION)
		if promotion and (player:isPremium() or not premiumGated) then
			player:setVocation(promotion)
		end
	end

	player:registerEvent("PlayerDeath")
	return true
end

creatureevent:register()
