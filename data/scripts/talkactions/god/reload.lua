local talkaction = TalkAction("/reload")

-- What the server can load again while it runs. The rest needs a restart.
local reloadTypes = {
	["all"] = RELOAD_TYPE_ALL,

	["npc"] = RELOAD_TYPE_NPCS,
	["npcs"] = RELOAD_TYPE_NPCS,

	["talk"] = RELOAD_TYPE_TALKACTIONS,
	["talkaction"] = RELOAD_TYPE_TALKACTIONS,
	["talkactions"] = RELOAD_TYPE_TALKACTIONS,

	["spell"] = RELOAD_TYPE_SPELLS,
	["spells"] = RELOAD_TYPE_SPELLS,
	["rune"] = RELOAD_TYPE_SPELLS,
	["runes"] = RELOAD_TYPE_SPELLS,

	-- creaturescripts, eventcallbacks and globalevents
	["scripts"] = RELOAD_TYPE_SCRIPTS
}

function talkaction.onSay(player, words, param)
	if not player:getGroup():getAccess() then
		return true
	end

	if player:getAccountType() < ACCOUNT_TYPE_GOD then
		return false
	end

	logCommand(player, words, param)

	local reloadType = reloadTypes[param:lower()]
	if not reloadType then
		player:sendTextMessage(MESSAGE_STATUS_CONSOLE_BLUE, "Only spells, talkactions, npcs, scripts or all can be reloaded. Restart the server for anything else.")
		return false
	end

	Game.reload(reloadType)
	player:sendTextMessage(MESSAGE_STATUS_CONSOLE_BLUE, string.format("Reloading %s. The server log shows any errors.", param:lower()))
	return false
end

talkaction:separator(" ")
talkaction:register()
