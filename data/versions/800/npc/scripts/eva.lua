-- 7.9 banker (8.0 and 8.60): data/npc/scripts/eva.lua plus the bank account (catalog
-- bank_800, docs/860/BANK_860.md). Hand-written overlay; keep in step with the base script.

local npc = NpcType("Eva")
npc:appearance({ lookType = 136, lookHead = 96, lookBody = 60, lookLegs = 95, lookFeet = 0 })
npc:movement({ radius = 1, speed = 5 })
npc:health(100)
npc:sex(0)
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
			{ say = "Welcome %N! What can I do for you?" },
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
			{ select = true },
		},
		actions = {
			{ idle = true },
		},
	},
	{
		line = 16,
		when = {
			{ situation = "busy" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "Sorry %N, I am already talking to a customer. Take a seat, please." },
			{ queue = true },
		},
	},
	{
		line = 17,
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
		line = 18,
		when = {
			{ situation = "busy" },
			{ select = true },
		},
		actions = {
			{ nop = true },
		},
	},
	{
		line = 19,
		when = {
			{ situation = "vanish" },
			{ select = true },
		},
		actions = {
			{ say = "Good bye." },
		},
	},
	{
		line = 21,
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Good bye." },
			{ idle = true },
		},
	},
	{
		line = 22,
		when = {
			{ words = { "farewell" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 23,
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I work in this bank. I can change money for you." },
		},
	},
	{
		line = 24,
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "I am Eva." },
		},
	},
	{
		line = 25,
		when = {
			{ words = { "time" } },
		},
		actions = {
			{ say = "It is exactly %T." },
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
