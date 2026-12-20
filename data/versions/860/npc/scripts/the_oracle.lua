-- 8.60 Oracle: data/npc/scripts/the_oracle.lua with the 8.53 rule that Rookgaard can only
-- be left at level 8 or 9 (TibiaWiki "The Oracle" rev 317810, "Rookgaard" rev 314961: "if
-- you reach level 10 on the island, you will have to stay") and the 8.2 trip to the Island
-- of Destiny (data/versions/860/npc/lib/destiny.lua). Hand-written overlay; keep in step
-- with the base.
--
-- The 2010 pages record no answer to level 10 or higher: she stays silent. Below level 8
-- she keeps her 7.72 answer. The Island of Destiny question is the later "The
-- Oracle/Transcripts" rev 707701 (2017), the dialogue the page says 8.2 introduced; it is
-- asked only when the map has an "Island of Destiny" town, else the 7.72 choice of town
-- and vocation follows.

local npc = NpcType("The Oracle")
npc:appearance({ lookType = 0, lookHead = 0, lookBody = 0, lookLegs = 0, lookFeet = 0, lookTypeEx = 2031 })
npc:movement({ radius = 0, speed = 1 })
npc:health(100)
npc:sex(0)
npc:race(1)

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = {
		{
			line = 13,
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ say = "%N, ARE YOU PREPARED TO FACE YOUR DESTINY?" },
			},
		},
		{
			line = 14,
			when = {
				{ situation = "address" },
				{ words = { "hi$" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 15,
			when = {
				{ situation = "address" },
				{ words = { "greet" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ idle = true },
			},
		},
		{
			when = {
				{ situation = "address" },
				{ words = { "hi$" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ idle = true },
			},
		},
		{
			when = {
				{ situation = "address" },
				{ words = { "greet" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ idle = true },
			},
		},
		{
			line = 16,
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
				{ select = true },
			},
			actions = {
				{ say = "CHILD! COME BACK WHEN YOU HAVE GROWN UP!" },
				{ idle = true },
			},
		},
		{
			line = 17,
			when = {
				{ situation = "address" },
				{ words = { "hi$" } },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 18,
			when = {
				{ situation = "address" },
				{ words = { "greet" } },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 19,
			when = {
				{ situation = "address" },
				{ select = true },
			},
			actions = {
				{ idle = true },
			},
		},
		{
			line = 20,
			when = {
				{ situation = "busy" },
				{ words = { "hello$" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ say = "WAIT UNTIL IT IS YOUR TURN!" },
				{ queue = true },
			},
		},
		{
			line = 21,
			when = {
				{ situation = "busy" },
				{ words = { "hi$" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 22,
			when = {
				{ situation = "busy" },
				{ words = { "greet" } },
				{ expr = { level = true }, op = ">=", rhs = 8 },
				{ expr = { level = true }, op = "<=", rhs = 9 },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			when = {
				{ situation = "busy" },
				{ words = { "hello$" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ nop = true },
			},
		},
		{
			when = {
				{ situation = "busy" },
				{ words = { "hi$" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ nop = true },
			},
		},
		{
			when = {
				{ situation = "busy" },
				{ words = { "greet" } },
				{ expr = { level = true }, op = ">=", rhs = 10 },
				{ select = true },
			},
			actions = {
				{ nop = true },
			},
		},
		{
			line = 23,
			when = {
				{ situation = "busy" },
				{ words = { "hello$" } },
				{ select = true },
			},
			actions = {
				{ say = "CHILD! COME BACK WHEN YOU HAVE GROWN UP!" },
			},
		},
		{
			line = 24,
			when = {
				{ situation = "busy" },
				{ words = { "hi$" } },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 25,
			when = {
				{ situation = "busy" },
				{ words = { "greet" } },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 26,
			when = {
				{ situation = "busy" },
				{ select = true },
			},
			actions = {
				{ nop = true },
			},
		},
		{
			line = 27,
			when = {
				{ situation = "vanish" },
				{ select = true },
			},
			actions = {
				{ say = "COME BACK WHEN YOU ARE PREPARED TO FACE YOUR DESTINY!" },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 10 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "SO BE IT!" },
				{ custom = "oracle_to_destiny" },
				{ idle = true },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 10 },
			},
			actions = {
				{ say = "COME BACK WHEN YOU ARE PREPARED TO FACE YOUR DESTINY!" },
				{ idle = true },
			},
		},
		{
			when = {
				{ words = { "yes" } },
				{ custom = "island_of_destiny" },
			},
			actions = {
				{ say = "I WILL BRING YOU TO THE ISLAND OF DESTINY AND YOU WILL BE UNABLE TO RETURN HERE! ARE YOU SURE?" },
				{ set = { var = "topic", value = 10 } },
			},
		},
		{
			line = 29,
			when = {
				{ words = { "yes" } },
				{ property = "premium" },
			},
			actions = {
				{ say = "IN WHICH TOWN DO YOU WANT TO LIVE: CARLIN, EDRON, THAIS, OR VENORE?" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 30,
			when = {
				{ words = { "yes" } },
			},
			actions = {
				{ say = "IN WHICH TOWN DO YOU WANT TO LIVE: CARLIN, THAIS, OR VENORE?" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 31,
			when = {
				{ words = { "bye" } },
				{ select = true },
			},
			actions = {
				{ say = "COME BACK WHEN YOU ARE PREPARED TO FACE YOUR DESTINY!" },
				{ idle = true },
			},
		},
		{
			line = 32,
			when = {
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 34,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "thais" } },
			},
			actions = {
				{ set = { var = "data", value = 1 } },
				{ say = "IN THAIS! AND WHAT PROFESSION HAVE YOU CHOSEN: KNIGHT, PALADIN, SORCERER, OR DRUID?" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 35,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "carlin" } },
			},
			actions = {
				{ set = { var = "data", value = 2 } },
				{ say = "IN CARLIN! AND WHAT PROFESSION HAVE YOU CHOSEN: KNIGHT, PALADIN, SORCERER, OR DRUID?" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 36,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "venore" } },
			},
			actions = {
				{ set = { var = "data", value = 3 } },
				{ say = "IN VENORE! AND WHAT PROFESSION HAVE YOU CHOSEN: KNIGHT, PALADIN, SORCERER, OR DRUID?" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 37,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "edron" } },
				{ property = "premium" },
			},
			actions = {
				{ set = { var = "data", value = 4 } },
				{ say = "IN EDRON! AND WHAT PROFESSION HAVE YOU CHOSEN: KNIGHT, PALADIN, SORCERER, OR DRUID?" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 38,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "edron" } },
			},
			actions = {
				{ say = "YOU NEED A PREMIUM ACCOUNT IN ORDER TO GO THERE!" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 39,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ property = "premium" },
			},
			actions = {
				{ say = "CARLIN, EDRON, THAIS, OR VENORE?" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 40,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
			},
			actions = {
				{ say = "CARLIN, THAIS, OR VENORE?" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 42,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "knight" } },
			},
			actions = {
				{ set = { var = "type", value = 1 } },
				{ say = "A KNIGHT! ARE YOU SURE? THIS DECISION IS IRREVERSIBLE!" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 43,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "paladin" } },
			},
			actions = {
				{ set = { var = "type", value = 2 } },
				{ say = "A PALADIN! ARE YOU SURE? THIS DECISION IS IRREVERSIBLE!" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 44,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "sorcerer" } },
			},
			actions = {
				{ set = { var = "type", value = 3 } },
				{ say = "A SORCERER! ARE YOU SURE? THIS DECISION IS IRREVERSIBLE!" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 45,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "druid" } },
			},
			actions = {
				{ set = { var = "type", value = 4 } },
				{ say = "A DRUID! ARE YOU SURE? THIS DECISION IS IRREVERSIBLE!" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 46,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
			},
			actions = {
				{ say = "KNIGHT, PALADIN, SORCERER, OR DRUID?" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 48,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
				{ expr = { session = "data" }, op = "=", rhs = 1 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "SO BE IT!" },
				{ profession = { session = "type" } },
				{ startPosition = { x = 32369, y = 32241, z = 7 } },
				{ idle = true },
				{ effectOpp = 11 },
				{ teleport = { x = 32369, y = 32241, z = 7 } },
				{ effectOpp = 11 },
			},
		},
		{
			line = 49,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
				{ expr = { session = "data" }, op = "=", rhs = 2 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "SO BE IT!" },
				{ profession = { session = "type" } },
				{ startPosition = { x = 32360, y = 31782, z = 7 } },
				{ idle = true },
				{ effectOpp = 11 },
				{ teleport = { x = 32360, y = 31782, z = 7 } },
				{ effectOpp = 11 },
			},
		},
		{
			line = 50,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
				{ expr = { session = "data" }, op = "=", rhs = 3 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "SO BE IT!" },
				{ profession = { session = "type" } },
				{ startPosition = { x = 32957, y = 32076, z = 7 } },
				{ idle = true },
				{ effectOpp = 11 },
				{ teleport = { x = 32957, y = 32076, z = 7 } },
				{ effectOpp = 11 },
			},
		},
		{
			line = 51,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
				{ expr = { session = "data" }, op = "=", rhs = 4 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "SO BE IT!" },
				{ profession = { session = "type" } },
				{ startPosition = { x = 33217, y = 31814, z = 8 } },
				{ idle = true },
				{ effectOpp = 11 },
				{ teleport = { x = 33217, y = 31814, z = 8 } },
				{ effectOpp = 11 },
			},
		},
	},
}))

npc:register()
