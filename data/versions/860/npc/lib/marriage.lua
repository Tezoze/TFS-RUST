-- 8.5 marriage (Summer Update 2009): the wedding ceremony at Lynda and the divorce at
-- Brewster. Shared custom actions for data/versions/860/npc/scripts/{lynda,brewster}.lua;
-- see docs/860/HOUSES_MARRIAGE_DESTINY_860.md.
--
-- TibiaWiki "Marriage" rev 308874 (2010-07-07): each partner brings a Wedding Ring and a
-- Wedding Outfit Box; both talk to the priest; the rings are then engraved; no level or
-- premium needed; one spouse at a time. Divorce: one partner asks Brewster (5,000 gold) and
-- both Engraved Wedding Rings break. "Engraved Wedding Ring" rev 259376: "Player name &
-- Player name forever - married on Date."; "Wedding Outfit Box" rev 246888: "Needed to get
-- married."; "Broken Wedding Ring" rev 255970.
--
-- State: player storage 8500 holds the spouse's character id (the shard's own key; the
-- 7.72 data has no marriage column), 8501 the time the first partner spoke her vow.
-- A partner who is offline when the other divorces finds the bond ended the next time he
-- talks to Lynda or Brewster (his spouse's storage is read from the database).

NpcMarriage = {}

NpcMarriage.WEDDING_RING = 3004
NpcMarriage.ENGRAVED_RING = 9585
NpcMarriage.BROKEN_RING = 9593
NpcMarriage.OUTFIT_BOX = 9586
NpcMarriage.SPOUSE = 8500
NpcMarriage.VOW = 8501
-- How long the first vow waits for the partner (the shard's own; the wiki gives none).
NpcMarriage.VOW_SECONDS = 15 * 60
NpcMarriage.DIVORCE_PRICE = 5000 -- Brewster ("Marriage" rev 308874)

NpcMarriage.TOPIC_DIVORCE = 1301
NpcMarriage.TOPIC_DIVORCE_SURE = 1302
NpcMarriage.TOPIC_DIVORCE_PAY = 1303

-- Lines: "wiki" are quoted by "Marriage" rev 308874 (they are also Lynda's 7.72 lines);
-- "later" by "Lynda/Transcripts" rev 552953 (2014); the rest are the shard's own.
NpcMarriage.texts = {
	ask = "You want me to initiate a marriage ceremony?", -- wiki
	needItems = "Before we can start the marriage ceremony, each of you need to hand me a blank wedding ring and a box with a wedding outfit.", -- later
	married = "You are already married.",
	wedded = "So by the powers of the gods your souls are now bound together for eternity. May the gods watch with grace over your further life as a married couple. Go now and celebrate your marriage!", -- wiki
	refuse = "Perhaps another time. Marriage isn't a step one should consider without love in the heart.", -- 7.72 Lynda
	notMarried = "<hicks> But you are not married.",
	divorced = "<hicks> There you go. You are a free soul again.",
}

local t = NpcMarriage.texts

local function spouseOf(player)
	local guid = player:getStorageValue(NpcMarriage.SPOUSE)
	if guid == nil or guid <= 0 then
		return nil
	end
	return guid
end

local function onlineByGuid(guid)
	for _, other in ipairs(Game.getPlayers() or {}) do
		if other:getGuid() == guid then
			return other
		end
	end
	return nil
end

-- The engraved ring of `player` breaks and the bond ends.
local function breakBond(player)
	player:setStorageValue(NpcMarriage.SPOUSE, -1)
	local ring = player:getItemById(NpcMarriage.ENGRAVED_RING, true)
	if ring then
		ring:transform(NpcMarriage.BROKEN_RING)
		ring:setAttribute(ITEM_ATTRIBUTE_DESCRIPTION, "")
	end
end

-- An offline spouse who divorced in the meantime: his storage no longer names `player`.
-- The query returns his row whenever he exists, so a failed query (or no database, in tests)
-- changes nothing.
function NpcMarriage.refresh(player)
	local guid = spouseOf(player)
	if not guid or onlineByGuid(guid) or not db or not db.storeQuery then
		return
	end
	local query = db.storeQuery(string.format(
		"SELECT `s`.`value` AS `spouse` FROM `players` AS `p` LEFT JOIN `player_storage` AS `s` "
			.. "ON `s`.`player_id` = `p`.`id` AND `s`.`key` = %d WHERE `p`.`id` = %d",
		NpcMarriage.SPOUSE, guid))
	if not query then
		return
	end
	local partner = result.getNumber(query, "spouse")
	result.free(query)
	if partner ~= player:getGuid() then
		breakBond(player)
	end
end

function NpcMarriage.isMarried(player)
	NpcMarriage.refresh(player)
	return spouseOf(player) ~= nil
end

local function hasItems(player)
	return player:getItemCount(NpcMarriage.WEDDING_RING) > 0
		and player:getItemCount(NpcMarriage.OUTFIT_BOX) > 0
end

-- "marriage" / "ceremony": the 7.72 question, once the items are there.
NpcSharedAction("marriage_start", function(npc, player, vars)
	if NpcMarriage.isMarried(player) then
		npc:say(t.married)
		vars.topic = 0
	elseif not hasItems(player) then
		npc:say(t.needItems)
		vars.topic = 0
	else
		npc:say(t.ask)
		vars.topic = 5
	end
end)

-- The first partner's "yes": her soul is bound, the partner may now name her.
NpcSharedAction("marriage_vow", function(npc, player, vars)
	player:setStorageValue(NpcMarriage.VOW, os.time())
end)

-- "My heart belongs to <name>": remember whom the second partner named.
NpcSharedAction("marriage_heart", function(npc, player, vars)
	local name = string.match(vars.message or "", "[Tt][Oo]%s+(.-)%s*[%.!]*$")
	vars.text = name or ""
end)

local function canWed(player, partner)
	if not partner or partner:getGuid() == player:getGuid() then
		return false
	end
	local vow = partner:getStorageValue(NpcMarriage.VOW)
	if vow == nil or vow <= 0 or os.time() - vow > NpcMarriage.VOW_SECONDS then
		return false
	end
	if NpcMarriage.isMarried(player) or NpcMarriage.isMarried(partner) then
		return false
	end
	return hasItems(player) and hasItems(partner)
end

local function engrave(player, text, spouse)
	player:removeItem(NpcMarriage.OUTFIT_BOX, 1)
	local ring = player:getItemById(NpcMarriage.WEDDING_RING, true)
	ring:transform(NpcMarriage.ENGRAVED_RING)
	ring:setAttribute(ITEM_ATTRIBUTE_DESCRIPTION, text)
	player:setStorageValue(NpcMarriage.SPOUSE, spouse:getGuid())
	player:setStorageValue(NpcMarriage.VOW, -1)
end

-- The second partner's "yes": both rings are engraved, the boxes go, the bond is stored.
NpcSharedAction("marriage_wed", function(npc, player, vars)
	local partner = Player(vars.text or "")
	if not canWed(player, partner) then
		npc:say(t.refuse)
		vars.topic = 0
		vars.text = ""
		return
	end
	local text = string.format("%s & %s forever - married on %s.", partner:getName(),
		player:getName(), os.date("%d %b %Y"))
	engrave(partner, text, player)
	engrave(player, text, partner)
	npc:say(t.wedded)
	npc:getPosition():sendMagicEffect(13) -- the 7.72 ceremony effects (effectMe 13, effectOpp 14)
	player:getPosition():sendMagicEffect(14)
	partner:getPosition():sendMagicEffect(14)
	vars.topic = 0
	vars.text = ""
end)

-- Brewster's "divorce": only for a married character.
NpcSharedAction("divorce_start", function(npc, player, vars)
	if not NpcMarriage.isMarried(player) then
		npc:say(t.notMarried)
		vars.topic = 0
		return
	end
	npc:say("<hicks> What, a divorce? Do you yearn for the joys of singledom? <hicks> I know it well, my marriage was a battleground... but less of that. Are you unhappily married?")
	vars.topic = NpcMarriage.TOPIC_DIVORCE
end)

-- Paid: both rings break (the spouse's now if online, else at his next visit).
NpcSharedAction("divorce", function(npc, player, vars)
	local guid = spouseOf(player)
	if not guid then
		npc:say(t.notMarried)
		vars.topic = 0
		return
	end
	-- Paid with the gold carried: NPCs take no bank gold in 8.60 ("NPC Trade" rev 289772).
	if not player:removeMoney(NpcMarriage.DIVORCE_PRICE) then
		npc:say("Damn, I bet <hicks> your cheating spouse took all of your money <hicks> from you. You're as poor as a church mouse. <hicks>")
		vars.topic = 0
		return
	end
	breakBond(player)
	local spouse = onlineByGuid(guid)
	if spouse then
		breakBond(spouse)
	end
	npc:say(t.divorced)
	vars.topic = 0
end)
