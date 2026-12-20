-- 7.9 banker (8.0): data/npc/scripts/tesha.lua plus the bank account (catalog bank_800,
-- docs/860/BANK_860.md). Hand-written overlay; keep in step with the base script. 8.60 has its
-- own (data/versions/860/npc/scripts/tesha.lua, with the 8.60 trade window).

local npc = NpcType("Tesha")
npc:appearance({ lookType = 140, lookHead = 77, lookBody = 32, lookLegs = 81, lookFeet = 93 })
npc:movement({ radius = 2, speed = 2 })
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
			{ say = "Be mourned pilgrim in flesh." },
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
			{ say = "Be mourned pilgrim in flesh." },
		},
	},
	{
		line = 15,
		when = {
			{ situation = "address" },
			{ words = { "be" } },
			{ words = { "mourned" } },
			{ words = { "pilgrim" } },
			{ words = { "flesh" } },
			{ select = true },
		},
		actions = {
			{ say = "Be mourned pilgrim in flesh." },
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
		line = 18,
		when = {
			{ situation = "busy" },
			{ words = { "hello$" } },
			{ select = true },
		},
		actions = {
			{ say = "Mourned %N, know that I am busy." },
			{ queue = true },
		},
	},
	{
		line = 19,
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
		line = 20,
		when = {
			{ situation = "busy" },
			{ words = { "be" } },
			{ words = { "mourned" } },
			{ words = { "pilgrim" } },
			{ words = { "flesh" } },
			{ select = true },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 21,
		when = {
			{ situation = "busy" },
			{ select = true },
		},
		actions = {
			{ nop = true },
		},
	},
	{
		line = 22,
		when = {
			{ situation = "vanish" },
			{ select = true },
		},
		actions = {
			{ say = "May enlightenment be your path." },
		},
	},
	{
		line = 24,
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "May enlightenment be your path." },
			{ idle = true },
		},
	},
	{
		line = 25,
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
			{ say = "I sell and buy gems and jewelry." },
		},
	},
	{
		line = 27,
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "I am the mourned Tesha." },
		},
	},
	{
		line = 28,
		when = {
			{ words = { "time" } },
		},
		actions = {
			{ say = "Time is yet another burden that lies heavy on our mortal bodies." },
		},
	},
	{
		line = 29,
		when = {
			{ words = { "temple" } },
		},
		actions = {
			{ say = "The temple can offer us guidance and solace in our mortal existence." },
		},
	},
	{
		line = 30,
		when = {
			{ words = { "pharaoh" } },
		},
		actions = {
			{ say = "He is the benevolent father of this nation. Blessed be our saviour." },
		},
	},
	{
		line = 31,
		when = {
			{ words = { "oldpharaoh" } },
		},
		actions = {
			{ say = "This poor man could not comprehend his son's wisdom. Perhaps he has spelled his own eternal doom." },
		},
	},
	{
		line = 32,
		when = {
			{ words = { "scarab" } },
		},
		actions = {
			{ say = "The priests say they are sacred beings, although ... <whispers>I find them scary!" },
		},
	},
	{
		line = 33,
		when = {
			{ words = { "chosen" } },
		},
		actions = {
			{ say = "I can only hope my humble work for our community and for the temple will make me worthy one day to be elevated to the rank of a chosen one. One to whom the path of ascension is opened up through undeath." },
		},
	},
	{
		line = 35,
		when = {
			{ words = { "tibia" } },
		},
		actions = {
			{ say = "The world is so huge, and I have seen so little. Perhaps if I am chosen one day I will travel and see it all." },
		},
	},
	{
		line = 36,
		when = {
			{ words = { "carlin" } },
		},
		actions = {
			{ say = "Those citites are so far away. So far that the enlightened preachings of our divine pharaoh cannot reach those poor misguided souls." },
		},
	},
	{
		line = 37,
		when = {
			{ words = { "thais" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 38,
		when = {
			{ words = { "edron" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 39,
		when = {
			{ words = { "venore" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 40,
		when = {
			{ words = { "kazordoon" } },
		},
		actions = {
			{ say = "Dwarves have a strong Akh. This makes them arrogant and deaf to the true creed." },
		},
	},
	{
		line = 41,
		when = {
			{ words = { "dwarves" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 42,
		when = {
			{ words = { "dwarfes" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 43,
		when = {
			{ words = { "ab'dendriel" } },
		},
		actions = {
			{ say = "Most elves lack the sincerity to strive for ascension. At least that's what the priests are telling us." },
		},
	},
	{
		line = 44,
		when = {
			{ words = { "elves" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 45,
		when = {
			{ words = { "elfes" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 46,
		when = {
			{ words = { "darama" } },
		},
		actions = {
			{ say = "In the desert the lines of life and death are clearly drawn. Because of this it is easier for us, its children, to focus on them. In the jungle those lines are fuzzy and blurred, and people easily fall victim to temptation." },
		},
	},
	{
		line = 47,
		when = {
			{ words = { "darashia" } },
		},
		actions = {
			{ say = "Those poor souls there might still be saved if only they listened." },
		},
	},
	{
		line = 48,
		when = {
			{ words = { "daraman" } },
		},
		actions = {
			{ say = "He was a great man. If he had left his mortal existence behind he might have become one of the greatest prophets of the true faith, second only to the pharaoh himself." },
		},
	},
	{
		line = 49,
		when = {
			{ words = { "Ankrahmun" } },
		},
		actions = {
			{ say = "This city is both a refuge and centre of learning for the believers of the true faith taught by his divine majesty the pharaoh." },
		},
	},
	{
		line = 51,
		when = {
			{ words = { "pharaoh" } },
		},
		actions = {
			{ say = "The pharaoh has such amazing patience with us puny mortals. He is truly a caring father of this nation." },
		},
	},
	{
		line = 52,
		when = {
			{ words = { "mortality" } },
		},
		actions = {
			{ say = "Mortality can be overcome. It is a sickness, but it can be cured through undeath." },
		},
	},
	{
		line = 53,
		when = {
			{ words = { "false" } },
			{ words = { "gods" } },
		},
		actions = {
			{ say = "These greedy beings are trying to devour us all. May the pharaoh thwart their evil plans and free us from their reign of terror!" },
		},
	},
	{
		line = 54,
		when = {
			{ words = { "ascension" } },
		},
		actions = {
			{ say = "Oh, I am not asking for much, you know. I mean, I really don't have to be a god or something. All I wish for is a bit of the wisdom that comes with ascension." },
		},
	},
	{
		line = 55,
		when = {
			{ words = { "Akh'rah" } },
			{ words = { "Uthun" } },
		},
		actions = {
			{ say = "I don't really understand this concept, but from what I know it is the three components that make up every being." },
		},
	},
	{
		line = 56,
		when = {
			{ words = { "Akh" } },
		},
		actions = {
			{ say = "Our body. The only physical part of the Akh'rah Uthun." },
		},
	},
	{
		line = 58,
		when = {
			{ words = { "undead" } },
		},
		actions = {
			{ say = "Undeath is the reward for a life of faith and service." },
		},
	},
	{
		line = 59,
		when = {
			{ words = { "undeath" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 60,
		when = {
			{ words = { "Rah" } },
		},
		actions = {
			{ say = "The Rah is our essence. The spiritual bond that keep the other parts of the Akh'rah Uthun together." },
		},
	},
	{
		line = 61,
		when = {
			{ words = { "uthun" } },
		},
		actions = {
			{ say = "The Uthun is all we learned in life." },
		},
	},
	{
		line = 62,
		when = {
			{ words = { "mourn" } },
		},
		actions = {
			{ say = "The dead mourn our tempted existence, and we mourn ourselves." },
		},
	},
	{
		line = 63,
		when = {
			{ words = { "arena" } },
		},
		actions = {
			{ say = "Look for it in the eastern part of the city." },
		},
	},
	{
		line = 64,
		when = {
			{ words = { "palace" } },
		},
		actions = {
			{ say = "Isn't the palace magnificent to behold? It is so impressive!" },
		},
	},
	{
		line = 66,
		when = {
			{ words = { "offer" } },
		},
		actions = {
			{ say = "I can offer you various gems, pearls or some wonderful jewels. I also change money." },
		},
	},
	{
		line = 67,
		when = {
			{ words = { "goods" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 68,
		when = {
			{ words = { "do" } },
			{ words = { "you" } },
			{ words = { "sell" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 69,
		when = {
			{ words = { "do" } },
			{ words = { "you" } },
			{ words = { "have" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 71,
		when = {
			{ words = { "gem" } },
		},
		actions = {
			{ say = "You can buy and sell small diamonds, small sapphires, small rubies, small emeralds, and small amethysts." },
		},
	},
	{
		line = 72,
		when = {
			{ words = { "pearl" } },
		},
		actions = {
			{ say = "There are white and black pearls you can buy or sell." },
		},
	},
	{
		line = 73,
		when = {
			{ words = { "jewel" } },
		},
		actions = {
			{ say = "Currently you can purchase wedding rings, golden amulets, and ruby necklaces." },
		},
	},
	{
		line = 74,
		when = {
			{ words = { "talon" } },
		},
		actions = {
			{ say = "I don't trade or work with these magic gems. It's better you ask a mage about this." },
		},
	},
	{
		line = 76,
		when = {
			{ words = { "wedding" } },
			{ words = { "ring" } },
		},
		actions = {
			{ set = { var = "type", value = 3004 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 990 } },
			{ say = "Do you want to buy a wedding ring for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 77,
		when = {
			{ words = { "golden" } },
			{ words = { "amulet" } },
		},
		actions = {
			{ set = { var = "type", value = 3013 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 6600 } },
			{ say = "Do you want to buy a golden amulet for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 78,
		when = {
			{ words = { "ruby" } },
			{ words = { "necklace" } },
		},
		actions = {
			{ set = { var = "type", value = 3016 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 3560 } },
			{ say = "Do you want to buy a ruby necklace for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 79,
		when = {
			{ words = { "white" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3026 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 320 } },
			{ say = "Do you want to buy a white pearl for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 80,
		when = {
			{ words = { "black" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3027 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 560 } },
			{ say = "Do you want to buy a black pearl for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 81,
		when = {
			{ words = { "small" } },
			{ words = { "diamond" } },
		},
		actions = {
			{ set = { var = "type", value = 3028 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 600 } },
			{ say = "Do you want to buy a small diamond for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 82,
		when = {
			{ words = { "small" } },
			{ words = { "sapphire" } },
		},
		actions = {
			{ set = { var = "type", value = 3029 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 500 } },
			{ say = "Do you want to buy a small sapphire for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 83,
		when = {
			{ words = { "small" } },
			{ words = { "ruby" } },
		},
		actions = {
			{ set = { var = "type", value = 3030 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 500 } },
			{ say = "Do you want to buy a small ruby for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 84,
		when = {
			{ words = { "small" } },
			{ words = { "emerald" } },
		},
		actions = {
			{ set = { var = "type", value = 3032 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 500 } },
			{ say = "Do you want to buy a small emerald for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 85,
		when = {
			{ words = { "small" } },
			{ words = { "amethyst" } },
		},
		actions = {
			{ set = { var = "type", value = 3033 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 400 } },
			{ say = "Do you want to buy a small amethyst for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 87,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "wedding" } },
			{ words = { "ring" } },
		},
		actions = {
			{ set = { var = "type", value = 3004 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 990, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A wedding rings for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 88,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "golden" } },
			{ words = { "amulet" } },
		},
		actions = {
			{ set = { var = "type", value = 3013 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 6600, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A golden amulets for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 89,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "ruby" } },
			{ words = { "necklace" } },
		},
		actions = {
			{ set = { var = "type", value = 3016 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 3560, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A ruby necklaces for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 90,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "white" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3026 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 320, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A white pearls for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 91,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "black" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3027 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 560, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A black pearls for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 92,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "diamond" } },
		},
		actions = {
			{ set = { var = "type", value = 3028 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 600, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A small diamonds for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 93,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "sapphire" } },
		},
		actions = {
			{ set = { var = "type", value = 3029 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 500, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A small sapphires for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 94,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "rub" } },
		},
		actions = {
			{ set = { var = "type", value = 3030 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 500, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A small rubies for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 95,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "emerald" } },
		},
		actions = {
			{ set = { var = "type", value = 3032 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 500, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A small emeralds for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 96,
		when = {
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "amethyst" } },
		},
		actions = {
			{ set = { var = "type", value = 3033 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 400, rhs = { capture = 1 } } } } },
			{ say = "Do you want to buy %A small amethysts for %P gold?" },
			{ set = { var = "topic", value = 1 } },
		},
	},
	{
		line = 98,
		when = {
			{ words = { "sell" } },
			{ words = { "white" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3026 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 160 } },
			{ say = "Do you want to sell a white pearl for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 99,
		when = {
			{ words = { "sell" } },
			{ words = { "black" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3027 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 280 } },
			{ say = "Do you want to sell a black pearl for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 100,
		when = {
			{ words = { "sell" } },
			{ words = { "small" } },
			{ words = { "diamond" } },
		},
		actions = {
			{ set = { var = "type", value = 3028 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 300 } },
			{ say = "Do you want to sell a small diamond for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 101,
		when = {
			{ words = { "sell" } },
			{ words = { "small" } },
			{ words = { "sapphire" } },
		},
		actions = {
			{ set = { var = "type", value = 3029 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 250 } },
			{ say = "Do you want to sell a small sapphire for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 102,
		when = {
			{ words = { "sell" } },
			{ words = { "small" } },
			{ words = { "ruby" } },
		},
		actions = {
			{ set = { var = "type", value = 3030 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 250 } },
			{ say = "Do you want to sell a small ruby for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 103,
		when = {
			{ words = { "sell" } },
			{ words = { "small" } },
			{ words = { "emerald" } },
		},
		actions = {
			{ set = { var = "type", value = 3032 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 250 } },
			{ say = "Do you want to sell a small emerald for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 104,
		when = {
			{ words = { "sell" } },
			{ words = { "small" } },
			{ words = { "amethyst" } },
		},
		actions = {
			{ set = { var = "type", value = 3033 } },
			{ set = { var = "amount", value = 1 } },
			{ set = { var = "price", value = 200 } },
			{ say = "Do you want to sell a small amethyst for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 106,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "white" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3026 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 160, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A white pearls for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 107,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "black" } },
			{ words = { "pearl" } },
		},
		actions = {
			{ set = { var = "type", value = 3027 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 280, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A black pearls for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 108,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "diamond" } },
		},
		actions = {
			{ set = { var = "type", value = 3028 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 300, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A small diamonds for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 109,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "sapphire" } },
		},
		actions = {
			{ set = { var = "type", value = 3029 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 250, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A small sapphires for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 110,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "rub" } },
		},
		actions = {
			{ set = { var = "type", value = 3030 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 250, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A small rubies for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 111,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "emerald" } },
		},
		actions = {
			{ set = { var = "type", value = 3032 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 250, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A small emeralds for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 112,
		when = {
			{ words = { "sell" } },
			{ capture = 1 },
			{ expr = 1, op = "<", rhs = { capture = 1 } },
			{ words = { "small" } },
			{ words = { "amethyst" } },
		},
		actions = {
			{ set = { var = "type", value = 3033 } },
			{ set = { var = "amount", value = { capture = 1 } } },
			{ set = { var = "price", value = { binary = { op = "*", lhs = 200, rhs = { capture = 1 } } } } },
			{ say = "Do you want to sell %A small amethysts for %P gold?" },
			{ set = { var = "topic", value = 2 } },
		},
	},
	{
		line = 114,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
			{ words = { "yes" } },
			{ expr = { countMoney = true }, op = ">=", rhs = { session = "price" } },
		},
		actions = {
			{ say = "Here you are." },
			{ deleteMoney = true },
			{ create = { item = { session = "type" } } },
		},
	},
	{
		line = 115,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
			{ words = { "yes" } },
		},
		actions = {
			{ say = "Come back, when you have enough money." },
		},
	},
	{
		line = 116,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1 },
		},
		actions = {
			{ say = "Hmm, but next time." },
		},
	},
	{
		line = 118,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 2 },
			{ words = { "yes" } },
			{ expr = { count = { session = "type" } }, op = ">=", rhs = { session = "amount" } },
		},
		actions = {
			{ say = "Ok. Here is your money." },
			{ delete = { item = { session = "type" } } },
			{ createMoney = true },
		},
	},
	{
		line = 119,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 2 },
			{ words = { "yes" } },
		},
		actions = {
			{ say = "Sorry, you do not have one." },
		},
	},
	{
		line = 120,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 2 },
			{ words = { "yes" } },
			{ expr = { session = "amount" }, op = ">", rhs = 1 },
		},
		actions = {
			{ say = "Sorry, you do not have that many." },
		},
	},
	{
		line = 121,
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 2 },
		},
		actions = {
			{ say = "Maybe next time." },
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
