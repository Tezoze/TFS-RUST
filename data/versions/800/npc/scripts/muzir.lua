-- 7.9 banker (8.0 and 8.60): data/npc/scripts/muzir.lua plus the bank account (catalog
-- bank_800, docs/860/BANK_860.md). Hand-written overlay; keep in step with the base script.

local npc = NpcType("Muzir")
npc:appearance({ lookType = 128, lookHead = 95, lookBody = 4, lookLegs = 11, lookFeet = 76 })
npc:movement({ radius = 1, speed = 10 })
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
			{ say = "Welcome %N! Daraman's blessings." },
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
			{ say = "Sorry %N, I am busy. Please wait for your turn." },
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
			{ say = "Daraman's blessings." },
		},
	},
	{
		line = 21,
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Daraman's blessings." },
			{ idle = true },
		},
	},
	{
		line = 22,
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I am honoured to be the grandwezir of the caliph." },
		},
	},
	{
		line = 23,
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "I am Muzir." },
		},
	},
	{
		line = 24,
		when = {
			{ words = { "time" } },
		},
		actions = {
			{ say = "It is exactly %T." },
		},
	},
	{
		line = 25,
		when = {
			{ words = { "caliph" } },
		},
		actions = {
			{ say = "I am caretaker for the fortune of our beloved and wise caliph." },
		},
	},
	{
		line = 26,
		when = {
			{ words = { "kazzan" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 27,
		when = {
			{ words = { "daraman" } },
		},
		actions = {
			{ say = "I take it upon me to involve myself with worldly issues for the prosperity of our community. I hope the taint of wealth does not harm my soul too much." },
		},
	},
	{
		line = 28,
		when = {
			{ words = { "wezir" } },
		},
		actions = {
			{ say = "I am responsible for the wealth of our beloved and wise caliph. I can also change money for you." },
		},
	},
	{
		line = 29,
		when = {
			{ words = { "wealth" } },
		},
		actions = {
			{ repeatPrevious = true },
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
