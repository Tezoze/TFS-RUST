-- 7.9 banker (8.0 and 8.60): data/npc/scripts/rokyn.lua plus the bank account (catalog
-- bank_800, docs/860/BANK_860.md). Hand-written overlay; keep in step with the base script.

local npc = NpcType("Rokyn")
npc:appearance({ lookType = 160, lookHead = 58, lookBody = 87, lookLegs = 57, lookFeet = 95 })
npc:movement({ radius = 2, speed = 10 })
npc:health(100)
npc:sex(1)
npc:race(1)

local rules = {}
NpcAppendRules(rules, {
	{
		line = 13,
		when = {
			{ situation = "address" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "Hiho, Hiho, %N! What can I do for you?" },
		},
	},
	{
		line = 14,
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
		line = 15,
		when = {
			{ situation = "address" },
			{ words = { "hiho$" } },
			{ select = true },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 16,
		when = {
			{ situation = "address" },
			{ select = true },
		},
		actions = {
			{ idle = true },
		},
	},
	{
		line = 17,
		when = {
			{ situation = "busy" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "Hey, %N gimme a minute, ok?" },
			{ queue = true },
		},
	},
	{
		line = 18,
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
		line = 19,
		when = {
			{ situation = "busy" },
			{ words = { "hiho$" } },
			{ select = true },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 20,
		when = {
			{ situation = "busy" },
			{ select = true },
		},
		actions = {
			{ nop = true },
		},
	},
	{
		line = 21,
		when = {
			{ situation = "vanish" },
			{ select = true },
		},
		actions = {
			{ say = "Yeah, bye." },
		},
	},
	{
		line = 23,
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Good bye." },
			{ idle = true },
		},
	},
	{
		line = 24,
		when = {
			{ words = { "farewell" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 26,
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I can change money for you." },
		},
	},
	{
		line = 27,
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "I am Rokyn Pursesniffer, son of Fire, proud member of the Molten Rock fellowship." },
		},
	},
	{
		line = 28,
		when = {
			{ words = { "time" } },
		},
		actions = {
			{ say = "It is exactly %T right now." },
		},
	},
})
NpcAppendRules(rules, NpcCatalogs["bank-800"])
NpcAppendRules(rules, NpcCatalogs["gen-bank"])
npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
