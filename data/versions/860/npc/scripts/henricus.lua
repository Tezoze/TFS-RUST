-- 8.60 Henricus, the Lord Inquisitor (Thais), not in the 7.72 data: the Blessing of the
-- Inquisition. Hand-written for the 8.60 overlay; placed by a newer map
-- (docs/860/HOUSES_MARRIAGE_DESTINY_860.md).
--
-- TibiaWiki "Henricus" rev 281412 (2010-02-21): he "sells the Blessing of the Inquisition
-- after completing The Inquisition Quest" - all blessings for 110% of their price.
-- "Blessing of the Inquisition" rev 270860 (2009-12-07): all five blessings at once, 11,000
-- gold to level 30, 5 x 1.1 x (200 x (level - 30) + 2000) above, 110,000 from level 120; the
-- offer is quoted below. The 8.41 price of one blessing ("Blessings" rev 317823) is 2,000 to
-- level 30, 200 x (level - 20) to 119 and 20,000 from 120, so the five cost 5.5 times that.
--
-- The Inquisition Quest is not in the data. Its end is quest value 8200 (the shard's own id):
-- until a quest sets it, Henricus does not offer the blessing.
-- No 2010 transcript for the rest: the greeting is the later "Henricus/Transcripts" rev
-- 536292 (2014); the busy, farewell, refusal and "not enough money" lines are the 7.72
-- blessers' (Norf); the line when the blessing is given is the shard's own. Appearance:
-- TFS 8.60 datapack (looks only).

local INQUISITION_DONE = 8200

-- 5.5 x the 8.41 blessing price: `low` up to level 30, `perLevel` * (level - 20) from 31 to
-- 119, `high` from 120. Comparisons are 1 or 0.
local function blessingPrice(perLevel, low, high)
	local function cmp(op, n)
		return { binary = { op = op, lhs = "level", rhs = n } }
	end
	local function mul(a, b)
		return { binary = { op = "*", lhs = a, rhs = b } }
	end
	local function add(a, b)
		return { binary = { op = "+", lhs = a, rhs = b } }
	end
	local scaled = mul(perLevel, { binary = { op = "-", lhs = "level", rhs = 20 } })
	return add(mul(low, cmp("<=", 30)), add(mul(high, cmp(">=", 120)), mul(scaled, mul(cmp(">", 30), cmp("<", 120)))))
end

local npc = NpcType("Henricus")
npc:appearance({ lookType = 132, lookHead = 79, lookBody = 0, lookLegs = 96, lookFeet = 0 })
npc:movement({ radius = 1, speed = 10 })
npc:health(100)
npc:sex(1)
npc:race(1)

local blessings = { 101, 102, 103, 104, 105 }

local give = {
	{ say = "So receive the blessing of the inquisition, %N." },
	{ deleteMoney = true },
	{ effectOpp = 13 },
}
for _, id in ipairs(blessings) do
	give[#give + 1] = { setQuestValue = { id = id, value = 1 } }
end

local rules = {}
NpcAppendRules(rules, {
	{
		when = { { situation = "address" }, { words = { "hello$" } }, { select = true } },
		actions = { { say = "Greetings, fellow believer %N!" } },
	},
	{
		when = { { situation = "address" }, { words = { "hi$" } }, { select = true } },
		actions = { { say = "Greetings, fellow believer %N!" } },
	},
	{
		when = { { situation = "address" }, { select = true } },
		actions = { { idle = true } },
	},
	{
		when = { { situation = "busy" }, { words = { "hi$" } }, { select = true } },
		actions = { { say = "Please wait a minute, %N." }, { queue = true } },
	},
	{
		when = { { situation = "busy" }, { words = { "hello$" } }, { select = true } },
		actions = { { say = "Please wait a minute, %N." }, { queue = true } },
	},
	{
		when = { { situation = "busy" }, { select = true } },
		actions = { { nop = true } },
	},
	{
		when = { { situation = "vanish" }, { select = true } },
		actions = { { say = "Good bye, %N!" } },
	},
	{
		when = { { words = { "bye" } } },
		actions = { { say = "Good bye, %N!" }, { idle = true } },
	},
	{
		when = {
			{ words = { "blessing" } },
			{ expr = { questValue = INQUISITION_DONE }, op = ">", rhs = 0 },
		},
		actions = {
			{ set = { var = "price", value = blessingPrice(1100, 11000, 110000) } },
			-- "Blessing of the Inquisition" rev 270860
			{ say = "Do you want to receive the blessing of the inquisition - which means all five available blessings - for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
			{ words = { "yes" } },
			{ expr = { countMoney = true }, op = "<", rhs = { session = "price" } },
			{ select = true },
		},
		actions = { { say = "Oh. You do not have enough money." } },
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
			{ words = { "yes" } },
			{ select = true },
		},
		actions = give,
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
			{ select = true },
		},
		actions = { { say = "Ok. Suits me." } },
	},
})

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
