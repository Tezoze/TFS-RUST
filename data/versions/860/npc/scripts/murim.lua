-- 8.60 banker and postman Murim (Farmine, Christmas 2009), not in the 7.72 data. Dialogue
-- from TibiaWiki "Murim/Transcripts" rev 281740 (2010-02-23); goods from "Murim" rev 281711.
-- Hand-written for the 8.60 overlay; placed by a newer map (docs/860/BANK_860.md).
-- Busy line: the 7.72 bankers'. Mail answers: the 8.60 post catalog (gen-post-860).
-- Appearance: TFS 8.60 datapack (looks only).

local npc = NpcType("Murim")
npc:appearance({ lookType = 160, lookHead = 116, lookBody = 24, lookLegs = 21, lookFeet = 39 })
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
			{ say = "Hello and welcome to the Farmine bank and post office, %N!" },
		},
	},
	{
		when = {
			{ situation = "address" },
			{ words = { "hi$" } },
			{ select = true },
		},
		actions = {
			{ say = "Hello and welcome to the Farmine bank and post office, %N!" },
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
			{ say = "Bye." },
		},
	},
	{
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Bye." },
			{ idle = true },
		},
	},
	{
		when = {
			{ words = { "farewell" } },
		},
		actions = {
			{ say = "Bye." },
			{ idle = true },
		},
	},
	{
		when = {
			{ words = { "trade" } },
		},
		actions = {
			{ openShop = true },
		},
	},
	{
		when = {
			{ words = { "farmine" } },
		},
		actions = {
			{ say = "A promising project for Kazordoon." },
		},
	},
	{
		when = {
			{ words = { "kazordoon" } },
		},
		actions = {
			{ say = "I hope this new project lets Kazordoon prosper. Half of my family is involved in Farmine one way or another. If things turn out well, we will earn a hefty sum of money." },
		},
	},
	{
		when = {
			{ words = { "mission" } },
		},
		actions = {
			{ say = "My only mission is to keep this little office running." },
		},
	},
	{
		when = {
			{ words = { "excalibug" } },
		},
		actions = {
			{ say = "A weapon of pure power - or a weapon of pure imagination. Who knows?" },
		},
	},
	{
		when = {
			{ words = { "dwarf" } },
		},
		actions = {
			{ say = "Ah, my proud brothers and sisters. Only dwarfs could succeed with such an immense tunnelling project." },
		},
	},
	{
		when = {
			{ words = { "ongulf" } },
		},
		actions = {
			{ say = "Now he is one-of-a-kind and a born leader." },
		},
	},
	{
		when = {
			{ words = { "esrik" } },
		},
		actions = {
			{ say = "If he only stopped bugging Ongulf about resources. We've already spent too much money on things that yield no immediate profit. ..." },
			{ say = "But in the end, only profit will convince the imperial mining guild to continue their support." },
		},
	},
	{
		when = {
			{ words = { "mining" } },
			{ words = { "guild" } },
		},
		actions = {
			{ say = "It took my three weeks with almost no sleep to do all the paperwork for my business permission, but it was worth it! ..." },
			{ say = "The guild is sticking to the old traditions and that is a good thing for sure." },
		},
	},
	{
		when = {
			{ words = { "elves" } },
		},
		actions = {
			{ say = "Luckily we're far away from them." },
		},
	},
})
NpcAppendRules(rules, NpcCatalogs["bank-800"])
NpcAppendRules(rules, NpcCatalogs["gen-bank"])
NpcAppendRules(rules, NpcCatalogs["gen-post-860"])
npc:shop({
	items = {
		{ id = 3507, buy = 1 }, -- sells Label 1 gp
		{ id = 3505, buy = 5 }, -- sells Letter 5 gp
		{ id = 20892, buy = 10 }, -- sells Parcel 10 gp
	},
})

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
