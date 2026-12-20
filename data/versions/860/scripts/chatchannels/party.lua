-- 8.4 Party channel (TibiaWiki `Updates/8.40` rev 257153, `Party Channel` rev 254560): every
-- party has its own channel; the server sends a line only to the speaker's party. The id is
-- this server's choice (own channels skip it). Leaving the party closes it (`party.rs`).
local channel = Channel(9, "Party")

function channel.canJoin(player)
	return player:getParty() ~= nil
end

channel:register()
