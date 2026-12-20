-- 8.60 equipment shopkeeper and banker Raffael (Island of Destiny), not in the 7.72 data.
-- Goods from TibiaWiki "Raffael" rev 214101 (2009-01-08). Lines limited to a vocation, to
-- premium vocations or to premium players (scarf, viking shield, egg, orange, brass armor
-- and legs, mage hat, ranger's cloak, magician's robe, soldier helmet, daramanian mace,
-- jagged sword, steel axe, steel shield, oracle figurine) are left out: the window cannot
-- restrict a line. Hand-written; placed by a newer map (docs/860/BANK_860.md).
-- No 2010 transcript: greeting, farewell and busy lines are the 7.72 bankers'.
-- Appearance: TFS 8.60 datapack (looks only).

local npc = NpcType("Raffael")
npc:appearance({ lookType = 140, lookHead = 60, lookBody = 24, lookLegs = 38, lookFeet = 0 })
npc:movement({ radius = 1, speed = 10 })
npc:health(100)
npc:sex(0)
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
			{ words = { "trade" } },
		},
		actions = {
			{ openShop = true },
		},
	},
	{
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "My name is Raffael." },
		},
	},
	{
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I sell equipment you may need on the mainland and buy what you will no longer need. You can also access your bank account here." },
		},
	},
})
NpcAppendRules(rules, NpcCatalogs["bank-860"])
NpcAppendRules(rules, NpcCatalogs["gen-bank"])
npc:shop({
	items = {
		{ id = 2854, buy = 20 }, -- sells Backpack 20 gp
		{ id = 3483, buy = 150 }, -- sells Fishing Rod 150 gp
		{ id = 3003, buy = 50 }, -- sells Rope 50 gp
		{ id = 3457, buy = 50 }, -- sells Shovel 50 gp
		{ id = 2920, buy = 2 }, -- sells Torch 2 gp
		{ id = 3492, buy = 1 }, -- sells Worm 1 gp
		{ id = 20266, buy = 45 }, -- sells Health Potion 45 gp
		{ id = 20268, buy = 50 }, -- sells Mana Potion 50 gp
		{ id = 3578, buy = 3 }, -- sells Fish 3 gp
		{ id = 3582, buy = 8 }, -- sells Ham 8 gp
		{ id = 3577, buy = 5 }, -- sells Meat 5 gp
		{ id = 3358, buy = 200, sell = 40 }, -- sells Chain Armor 200 gp; buys Chain Armor 40 gp
		{ id = 3552, buy = 10, sell = 2 }, -- sells Leather Boots 10 gp; buys Leather Boots 2 gp
		{ id = 3410, buy = 125, sell = 40 }, -- sells Plate Shield 125 gp; buys Plate Shield 40 gp
		{ id = 3362, buy = 50 }, -- sells Studded Legs 50 gp
		{ id = 3447, buy = 2 }, -- sells Arrow 2 gp
		{ id = 3350, buy = 350 }, -- sells Bow 350 gp
		{ id = 3277, buy = 10 }, -- sells Spear 10 gp (buys it from paladins only: not in the window)
		{ id = 3361, sell = 12 }, -- buys Leather Armor 12 gp
		{ id = 3378, sell = 20 }, -- buys Studded Armor 20 gp
		{ id = 3559, sell = 9 }, -- buys Leather Legs 9 gp
		{ id = 3286, sell = 30 }, -- buys Mace 30 gp
		{ id = 3264, sell = 25 }, -- buys Sword 25 gp
		{ id = 3336, sell = 10 }, -- buys Studded Club 10 gp
		{ id = 3294, sell = 10 }, -- buys Short Sword 10 gp
		{ id = 3273, sell = 12 }, -- buys Sabre 12 gp
		{ id = 3300, sell = 35 }, -- buys Katana 35 gp
		{ id = 3354, sell = 22 }, -- buys Brass Helmet 22 gp
		{ id = 3355, sell = 4 }, -- buys Leather Helmet 4 gp
		{ id = 3374, sell = 22 }, -- buys Legion Helmet 22 gp
		{ id = 3412, sell = 3 }, -- buys Wooden Shield 3 gp
		{ id = 3426, sell = 16 }, -- buys Studded Shield 16 gp
		{ id = 3411, sell = 25 }, -- buys Brass Shield 25 gp
		{ id = 3430, sell = 50 }, -- buys Copper Shield 50 gp
		{ id = 20283, sell = 5 }, -- buys Empty Potion Flask 5 gp
		{ id = 20284, sell = 5 }, -- buys Empty Potion Flask 5 gp
		{ id = 20285, sell = 5 }, -- buys Empty Potion Flask 5 gp
	},
})

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
