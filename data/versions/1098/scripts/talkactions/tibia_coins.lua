-- /coins name, amount: Tibia Coins for the account of a character that is online. A gamemaster's
-- coins can be given on to other characters.
local talkaction = TalkAction("/coins")

function talkaction.onSay(player, words, param)
	if player:getAccountType() < ACCOUNT_TYPE_GOD then
		return false
	end

	local params = string.split(param, ",")
	local target, amount = Player(params[1] or ""), math.floor(tonumber(params[2]) or 0)
	if not target or amount < 1 then
		player:sendTextMessage(MESSAGE_STATUS_CONSOLE_BLUE, "Use as: /coins name, amount. The character must be online.")
		return false
	end

	if target:addTibiaCoins(amount, true, "Gift from " .. player:getName()) then
		player:sendTextMessage(MESSAGE_STATUS_CONSOLE_BLUE, target:getName() .. " has got " .. amount .. " Tibia Coins.")
	end
	return false
end

talkaction:access(true)
talkaction:separator(" ")
talkaction:register()
