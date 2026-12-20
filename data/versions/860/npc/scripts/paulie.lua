-- 8.60 banker Paulie, not in the 7.72 data (TibiaWiki "Paulie" rev 318288: banker, Rookgaard).
-- Hand-written for the 8.60 overlay; placed by a newer map (docs/860/BANK_860.md).
-- No 2010 transcript: greeting, farewell and busy lines are the 7.72 bankers' (Ebenizer,
-- Suzy); name and job from the infobox. Bank: data/versions/860/npc/catalogs/bank_860.lua.
-- Rookgaard: a junior account (formulas.bank.juniorLimit, 1000 gold), no transfers.

local npc = NpcType("Paulie")
npc:appearance({ lookType = 128, lookHead = 78, lookBody = 86, lookLegs = 114, lookFeet = 116 })
npc:movement({ radius = 1, speed = 10 })
npc:health(100)
npc:sex(1)
npc:race(1)

local rules = {}
NpcAppendRules(rules, {
	{
		when = {
			{ situation = "address" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "Yes? What may I do for you, %N?" },
		},
	},
	{
		when = {
			{ situation = "address" },
			{ words = { "hi$" } },
			{ select = true },
		},
		actions = {
			{ say = "Yes? What may I do for you, %N?" },
		},
	},
	{
		when = {
			{ situation = "address" },
			{ select = true },
		},
		actions = {
			{ idle = true },
		},
	},
	{
		when = {
			{ situation = "busy" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "It's not your turn %N. Wait please." },
			{ queue = true },
		},
	},
	{
		when = {
			{ situation = "busy" },
			{ words = { "hi$" } },
			{ select = true },
		},
		actions = {
			{ say = "It's not your turn %N. Wait please." },
			{ queue = true },
		},
	},
	{
		when = {
			{ situation = "busy" },
			{ select = true },
		},
		actions = {
			{ nop = true },
		},
	},
	{
		when = {
			{ situation = "vanish" },
			{ select = true },
		},
		actions = {
			{ say = "Have a nice day." },
		},
	},
	{
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Have a nice day." },
			{ idle = true },
		},
	},
	{
		when = {
			{ words = { "farewell" } },
		},
		actions = {
			{ say = "Have a nice day." },
			{ idle = true },
		},
	},
	{
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "My name is Paulie." },
		},
	},
	{
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I am still training to be a bank clerk. I run the bank here." },
		},
	},
})
NpcAppendRules(rules, NpcCatalogs["bank-860"])
NpcAppendRules(rules, NpcCatalogs["gen-bank"])

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
