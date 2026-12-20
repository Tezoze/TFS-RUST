-- 8.60 Lynda: data/npc/scripts/lynda.lua with the 8.5 marriage (TibiaWiki "Marriage" rev
-- 308874, whose transcript is Lynda's 7.72 ceremony): both partners bring a wedding ring and a
-- wedding outfit box, the rings are engraved and the bond is kept. Shared actions:
-- data/versions/860/npc/lib/marriage.lua. Hand-written overlay; keep in step with the base.

local npc = NpcType("Lynda")
npc:appearance({ lookType = 138, lookHead = 79, lookBody = 83, lookLegs = 86, lookFeet = 114 })
npc:movement({ radius = 4, speed = 7 })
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
				{ property = "male" },
				{ words = { "my" } },
				{ words = { "heart" } },
				{ words = { "belongs" } },
				{ words = { "to" } },
				{ select = true },
			},
			actions = {
				{ custom = "marriage_heart" },
				{ say = "I ask thee, %N, will you honor your bride and stay at her side even in the darkest hours life could bring upon you?" },
				{ set = { var = "topic", value = 9 } },
			},
		},
		{
			line = 14,
			when = {
				{ situation = "address" },
				{ property = "female" },
				{ words = { "my" } },
				{ words = { "heart" } },
				{ words = { "belongs" } },
				{ words = { "to" } },
				{ select = true },
			},
			actions = {
				{ custom = "marriage_heart" },
				{ say = "I ask thee, %N, will you honor your groom and stay at his side even in the darkest hours life could bring upon you?" },
				{ set = { var = "topic", value = 9 } },
			},
		},
		{
			line = 15,
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
				{ words = { "lynda" } },
				{ select = true },
			},
			actions = {
				{ say = "Welcome in the name of the gods, pilgrim %N!" },
			},
		},
		{
			line = 16,
			when = {
				{ situation = "address" },
				{ words = { "hi$" } },
				{ words = { "lynda" } },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 17,
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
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
				{ select = true },
			},
			actions = {
				{ say = "%N! Please be patient, my child." },
				{ queue = true },
			},
		},
		{
			line = 21,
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
			line = 22,
			when = {
				{ situation = "busy" },
				{ select = true },
			},
			actions = {
				{ nop = true },
			},
		},
		{
			line = 23,
			when = {
				{ situation = "vanish" },
				{ select = true },
			},
			actions = {
				{ say = "May the gods be with you!" },
			},
		},
		{
			line = 25,
			when = {
				{ words = { "bye" } },
			},
			actions = {
				{ say = "Good bye, %N. May the gods guard you, my child!" },
				{ idle = true },
			},
		},
		{
			line = 26,
			when = {
				{ words = { "farewell" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 27,
			when = {
				{ words = { "job" } },
			},
			actions = {
				{ say = "I am a priest of the great pantheon." },
			},
		},
		{
			line = 28,
			when = {
				{ words = { "news" } },
			},
			actions = {
				{ say = "Sorry, I had no enlightening visions lately." },
			},
		},
		{
			line = 29,
			when = {
				{ words = { "name" } },
			},
			actions = {
				{ say = "My name is Lynda. And the spirits tell me that you are %N." },
			},
		},
		{
			line = 30,
			when = {
				{ words = { "tibia" } },
			},
			actions = {
				{ say = "The world of Tibia is the creation of the gods." },
			},
		},
		{
			line = 31,
			when = {
				{ words = { "how" } },
				{ words = { "are" } },
				{ words = { "you" } },
			},
			actions = {
				{ say = "Thank you, I'm fine, the gods are with me." },
			},
		},
		{
			line = 32,
			when = {
				{ words = { "sell" } },
			},
			actions = {
				{ say = "The grace of the gods must be earned, not bought!" },
			},
		},
		{
			line = 33,
			when = {
				{ words = { "sin$" } },
			},
			actions = {
				{ say = "Do you whish to confess your sins?" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 34,
			when = {
				{ words = { "sins$" } },
			},
			actions = {
				{ say = "Do you whish to confess your sins?" },
				{ set = { var = "topic", value = 3 } },
			},
		},
		{
			line = 35,
			when = {
				{ words = { "god$" } },
			},
			actions = {
				{ say = "The gods of good guard us and guide us, the gods of evil want to destroy us and steal our souls!" },
				{ set = { var = "topic", value = 2 } },
			},
		},
		{
			line = 36,
			when = {
				{ words = { "gods$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 37,
			when = {
				{ words = { "life" } },
			},
			actions = {
				{ say = "Life is a gift of the gods, honor life and don't destroy it." },
			},
		},
		{
			line = 38,
			when = {
				{ words = { "citizen" } },
			},
			actions = {
				{ say = "The things I know about our citizens are confidential." },
			},
		},
		{
			line = 39,
			when = {
				{ words = { "lugri" } },
			},
			actions = {
				{ say = "He is a follower of evil. May the gods punish him." },
			},
		},
		{
			line = 40,
			when = {
				{ words = { "king" } },
			},
			actions = {
				{ say = "King Tibianus is our benevolent sovereign." },
			},
		},
		{
			line = 41,
			when = {
				{ words = { "monster" } },
			},
			actions = {
				{ say = "They are creatures of the gods of evil!" },
			},
		},
		{
			line = 42,
			when = {
				{ words = { "quest" } },
			},
			actions = {
				{ say = "It is my mission to spread knowledge about the gods." },
			},
		},
		{
			line = 43,
			when = {
				{ words = { "mission" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 44,
			when = {
				{ words = { "gold" } },
			},
			actions = {
				{ set = { var = "price", value = 15 } },
				{ say = "Do you want to make a donation?" },
				{ set = { var = "topic", value = 1 } },
			},
		},
		{
			line = 45,
			when = {
				{ words = { "money" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 46,
			when = {
				{ words = { "donation" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 47,
			when = {
				{ words = { "fight" } },
			},
			actions = {
				{ say = "It is MY mission to teach, it is YOUR mission to fight!" },
			},
		},
		{
			line = 48,
			when = {
				{ words = { "slay" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 50,
			when = {
				{ words = { "help" } },
				{ expr = { hp = true }, op = "<", rhs = 40 },
				{ select = true },
			},
			actions = {
				{ say = "You are hurt, my child. I will heal your wounds." },
				{ hp = 40 },
				{ effectOpp = 13 },
			},
		},
		{
			line = 51,
			when = {
				{ words = { "help" } },
				{ expr = { poison = true }, op = ">", rhs = 0 },
				{ select = true },
			},
			actions = {
				{ say = "You are poisoned, my child. I will help you." },
				{ poison = { cycles = 0, param = 0 } },
				{ effectOpp = 14 },
			},
		},
		{
			line = 52,
			when = {
				{ words = { "help" } },
				{ expr = { burning = true }, op = ">", rhs = 0 },
				{ select = true },
			},
			actions = {
				{ say = "You are burning, my child. I will help you." },
				{ burning = { cycles = 0, param = 0 } },
				{ effectOpp = 15 },
			},
		},
		{
			line = 54,
			when = {
				{ words = { "heal$" } },
				{ expr = { burning = true }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "You are burning, my child. I will help you." },
				{ burning = { cycles = 0, param = 0 } },
				{ effectOpp = 15 },
			},
		},
		{
			line = 55,
			when = {
				{ words = { "heal$" } },
				{ expr = { poison = true }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "You are poisoned, my child. I will help you." },
				{ poison = { cycles = 0, param = 0 } },
				{ effectOpp = 14 },
			},
		},
		{
			line = 56,
			when = {
				{ words = { "heal$" } },
				{ expr = { hp = true }, op = "<", rhs = 40 },
			},
			actions = {
				{ say = "You are hurt, my child. I will heal your wounds." },
				{ hp = 40 },
				{ effectOpp = 13 },
			},
		},
		{
			line = 58,
			when = {
				{ words = { "heal$" } },
				{ property = "pvpenforced" },
			},
			actions = {
				{ say = "You aren't looking that bad." },
			},
		},
		{
			line = 59,
			when = {
				{ words = { "heal$" } },
			},
			actions = {
				{ say = "You aren't looking that bad. Sorry, I can't help you. But if you are looking for additional protection you should go on the pilgrimage of ashes." },
			},
		},
		{
			line = 62,
			when = {
				{ words = { "blessing" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ say = "The lifeforce of this world is waning. There are no more blessings avaliable on this world." },
			},
		},
		{
			line = 63,
			when = {
				{ words = { "pilgrimage" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 64,
			when = {
				{ words = { "ashes" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 66,
			when = {
				{ words = { "spiritual" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 67,
			when = {
				{ words = { "shielding" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 68,
			when = {
				{ words = { "sacred" } },
				{ words = { "places" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 69,
			when = {
				{ words = { "spark" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 70,
			when = {
				{ words = { "phoenix" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 71,
			when = {
				{ words = { "embrace" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 72,
			when = {
				{ words = { "fire" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 73,
			when = {
				{ words = { "suns" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 74,
			when = {
				{ words = { "wisdom" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 75,
			when = {
				{ words = { "solitude" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 78,
			when = {
				{ words = { "pilgrimage" } },
			},
			actions = {
				{ say = "Whenever you receive a lethal wound your lifeforce is damaged. With every single of the five blessings you have this damage will be reduced." },
			},
		},
		{
			line = 79,
			when = {
				{ words = { "ashes" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 80,
			when = {
				{ words = { "blessing" } },
			},
			actions = {
				{ say = "There are five different blessings available in five sacred places. These blessings are: the spiritual shielding, the spark of the phoenix, the embrace of tibia, the fire of the suns and the wisdom of solitude." },
			},
		},
		{
			line = 81,
			when = {
				{ words = { "sacred" } },
				{ words = { "places" } },
			},
			actions = {
				{ say = "Just ask in which of the five blessings you are interested in." },
			},
		},
		{
			line = 83,
			when = {
				{ words = { "spiritual" } },
				{ expr = { questValue = 104 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I see you received the spiritual shielding in the whiteflower temple south of Thais." },
			},
		},
		{
			line = 84,
			when = {
				{ words = { "shielding" } },
				{ expr = { questValue = 104 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 85,
			when = {
				{ words = { "spiritual" } },
			},
			actions = {
				{ say = "You can receive the spiritual shielding in the whiteflower temple south of Thais." },
			},
		},
		{
			line = 86,
			when = {
				{ words = { "shielding" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 88,
			when = {
				{ words = { "spark" } },
				{ expr = { questValue = 102 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I an sense that the spark of the phoenix already was given to you by the dwarven priests of earth and fire in Kazordoon." },
			},
		},
		{
			line = 89,
			when = {
				{ words = { "phoenix" } },
				{ expr = { questValue = 102 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 90,
			when = {
				{ words = { "spark" } },
			},
			actions = {
				{ say = "The spark of the phoenix is given by the dwarven priests of earth and fire in Kazordoon." },
			},
		},
		{
			line = 91,
			when = {
				{ words = { "phoenix" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 93,
			when = {
				{ words = { "embrace" } },
				{ expr = { questValue = 105 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can sense the druids north of Carlin provided you with the embrace of tibia." },
			},
		},
		{
			line = 94,
			when = {
				{ words = { "embrace" } },
			},
			actions = {
				{ say = "The druids north of Carlin can provide you with the embrace of tibia." },
			},
		},
		{
			line = 96,
			when = {
				{ words = { "fire" } },
				{ words = { "suns" } },
				{ expr = { questValue = 103 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can see you recieved the blessing of the two suns in the suntower near Ab'Dendriel ." },
			},
		},
		{
			line = 97,
			when = {
				{ words = { "suns" } },
				{ expr = { questValue = 103 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 98,
			when = {
				{ words = { "fire" } },
				{ words = { "suns" } },
			},
			actions = {
				{ say = "Ask for the blessing of the two suns in the suntower near Ab'Dendriel ." },
			},
		},
		{
			line = 99,
			when = {
				{ words = { "suns" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 102,
			when = {
				{ words = { "wisdom" } },
				{ expr = { questValue = 101 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can sense you already talked to the hermit Eremo on the isle of Cormaya and recieved this blessing." },
			},
		},
		{
			line = 103,
			when = {
				{ words = { "solitude" } },
				{ expr = { questValue = 101 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 104,
			when = {
				{ words = { "wisdom" } },
			},
			actions = {
				{ say = "Talk to the hermit Eremo on the isle of Cormaya about this blessing." },
			},
		},
		{
			line = 105,
			when = {
				{ words = { "solitude" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 108,
			when = {
				{ words = { "ferumbras" } },
			},
			actions = {
				{ say = "He is a favourite of the gods of evil and one of the champions of evil." },
			},
		},
		{
			line = 109,
			when = {
				{ words = { "time" } },
			},
			actions = {
				{ say = "Now, it is %T." },
			},
		},
		{
			line = 110,
			when = {
				{ words = { "excalibug" } },
			},
			actions = {
				{ say = "This fabled weapon was lost in ancient times. If someone found it, this person would be nearly invincible." },
			},
		},
		{
			line = 112,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "good" } },
			},
			actions = {
				{ say = "The gods we call the good ones are Fardos, Uman, the Elements, Suon, Crunor, Nornur, Bastesh, Kirok, Toth, and Banor." },
			},
		},
		{
			line = 113,
			when = {
				{ words = { "fardos" } },
			},
			actions = {
				{ say = "Fardos is the creator, the great obsever. He is our caretaker." },
			},
		},
		{
			line = 114,
			when = {
				{ words = { "uman" } },
			},
			actions = {
				{ say = "Uman is the positive aspect of magic. He brings us the secrets of the arcane arts." },
			},
		},
		{
			line = 115,
			when = {
				{ words = { "suon" } },
			},
			actions = {
				{ say = "Suon is the lifebringing sun. He observes the creation with love." },
			},
		},
		{
			line = 116,
			when = {
				{ words = { "crunor" } },
			},
			actions = {
				{ say = "Crunor, the great tree, is the father of all plantlife. He is a prominent god for many druids." },
			},
		},
		{
			line = 117,
			when = {
				{ words = { "nornur" } },
			},
			actions = {
				{ say = "Nornur is the mysterious god of fate. Who knows if he is its creator or just a chronist?" },
			},
		},
		{
			line = 118,
			when = {
				{ words = { "bastesh" } },
			},
			actions = {
				{ say = "Bastesh, the deep one, is the goddess of the sea and its creatures." },
			},
		},
		{
			line = 119,
			when = {
				{ words = { "kirok" } },
			},
			actions = {
				{ say = "Kirok, the mad one, is the god of scientists and jesters." },
			},
		},
		{
			line = 120,
			when = {
				{ words = { "toth" } },
			},
			actions = {
				{ say = "Toth, lord of death, is the keeper of the souls, the guardian of the afterlife." },
			},
		},
		{
			line = 121,
			when = {
				{ words = { "banor" } },
			},
			actions = {
				{ say = "Banor, the heavenly warrior, is the patron of all fighters against evil. He is the gift of the gods to inspire humanity." },
			},
		},
		{
			line = 122,
			when = {
				{ words = { "tibiasula" } },
			},
			actions = {
				{ say = "Tibiasula lost her life, but out of her essence the world was created." },
			},
		},
		{
			line = 124,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "tibia" } },
			},
			actions = {
				{ say = "Tibia is the essence of the elemental power of earth." },
			},
		},
		{
			line = 125,
			when = {
				{ words = { "sula" } },
			},
			actions = {
				{ say = "Sula is the essence of the elemental power of water." },
			},
		},
		{
			line = 126,
			when = {
				{ words = { "air" } },
			},
			actions = {
				{ say = "Air is one of the primal elemental forces, sometimes worshipped by tribal shamans." },
			},
		},
		{
			line = 127,
			when = {
				{ words = { "fire" } },
			},
			actions = {
				{ say = "Fire is one of the primal elemental forces, sometimes worshipped by tribal shamans." },
			},
		},
		{
			line = 129,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 2 },
				{ words = { "evil" } },
			},
			actions = {
				{ say = "The gods we call the evil ones are Zathroth, Fafnar, Brog, Urgith, and the Archdemons!" },
			},
		},
		{
			line = 130,
			when = {
				{ words = { "zathroth" } },
			},
			actions = {
				{ say = "Zathroth is the destructive aspect of magic. He is the deceiver and the thief of souls." },
			},
		},
		{
			line = 131,
			when = {
				{ words = { "fafnar" } },
			},
			actions = {
				{ say = "Fafnar is the scorching sun. She observes the creation with hate and jealousy." },
			},
		},
		{
			line = 132,
			when = {
				{ words = { "brog" } },
			},
			actions = {
				{ say = "Brog, the raging one, is the great destroyer. The berserk of darkness." },
			},
		},
		{
			line = 133,
			when = {
				{ words = { "urgith" } },
			},
			actions = {
				{ say = "The bonemaster Urgith is the lord of the undead and keeper of the damned souls." },
			},
		},
		{
			line = 134,
			when = {
				{ words = { "archdemons" } },
			},
			actions = {
				{ say = "The demons are followers of Zathroth. The cruelest are known as the ruthless seven." },
			},
		},
		{
			line = 135,
			when = {
				{ words = { "ruthless" } },
				{ words = { "seven" } },
			},
			actions = {
				{ say = "I dont want to talk about that subject!" },
			},
		},
		{
			line = 137,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "no" } },
			},
			actions = {
				{ say = "As you wish." },
			},
		},
		{
			line = 138,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "yes" } },
				{ expr = { countMoney = true }, op = ">=", rhs = { session = "price" } },
			},
			actions = {
				{ say = "May the gods bless you!" },
				{ deleteMoney = true },
				{ effectOpp = 15 },
			},
		},
		{
			line = 139,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1 },
				{ words = { "yes" } },
				{ expr = { countMoney = true }, op = "<", rhs = { session = "price" } },
			},
			actions = {
				{ say = "Dont be ashamed, but you lack the gold." },
			},
		},
		{
			line = 141,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "So tell me what shadows your soul, my child." },
				{ set = { var = "topic", value = 4 } },
			},
		},
		{
			line = 142,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 3 },
			},
			actions = {
				{ say = "As you wish." },
			},
		},
		{
			line = 143,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 4 },
			},
			actions = {
				{ say = "Meditate on that and pray for your soul." },
			},
		},
		{
			line = 145,
			when = {
				{ words = { "marriage" } },
			},
			actions = {
				{ custom = "marriage_start" },
			},
		},
		{
			line = 146,
			when = {
				{ words = { "ceremony" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 147,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 5 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "In the Name of the Gods of good, I ask thee, if both of you are prepared and ready!" },
				{ set = { var = "topic", value = 6 } },
			},
		},
		{
			line = 148,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 5 },
				{ words = { "i$" } },
				{ words = { "will$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 149,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 5 },
			},
			actions = {
				{ say = "Perhaps another time. Marriage isn't a step one should consider without love in the heart." },
			},
		},
		{
			line = 150,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 6 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "Silence please! I hereby invoke the attention of the eternal powers looking over our souls and lives. May the gods bless us!" },
				{ effectMe = 13 },
				{ set = { var = "topic", value = 7 } },
			},
		},
		{
			line = 151,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 6 },
				{ words = { "i$" } },
				{ words = { "will$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 152,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 7 },
				{ property = "male" },
				{ words = { "may" } },
				{ words = { "gods" } },
				{ words = { "bless" } },
				{ words = { "us" } },
			},
			actions = {
				{ say = "I ask thee, %N, will you honor your bride and stay at her side even in the darkest hours life could bring upon you?" },
				{ set = { var = "topic", value = 8 } },
			},
		},
		{
			line = 153,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 7 },
				{ property = "female" },
				{ words = { "may" } },
				{ words = { "gods" } },
				{ words = { "bless" } },
				{ words = { "us" } },
			},
			actions = {
				{ say = "I ask thee, %N, will you honor your groom and stay at his side even in the darkest hours life could bring upon you?" },
				{ set = { var = "topic", value = 8 } },
			},
		},
		{
			line = 154,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 8 },
				{ property = "male" },
				{ words = { "yes" } },
			},
			actions = {
				{ custom = "marriage_vow" },
				{ say = "So by the powers of the gods your soul is now bound to your bride. Bride, step forward and tell me to whom your heart belongs!" },
				{ effectOpp = 14 },
				{ idle = true },
			},
		},
		{
			line = 155,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 8 },
				{ property = "male" },
				{ words = { "i$" } },
				{ words = { "will$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 156,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 8 },
				{ property = "female" },
				{ words = { "yes" } },
			},
			actions = {
				{ custom = "marriage_vow" },
				{ say = "So by the powers of the gods your soul is now bound to your groom. Groom, step forward and tell me to whom your heart belongs!" },
				{ effectOpp = 14 },
				{ idle = true },
			},
		},
		{
			line = 157,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 8 },
				{ words = { "i$" } },
				{ words = { "will$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 158,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 9 },
				{ words = { "yes" } },
			},
			actions = {
				{ custom = "marriage_wed" },
				{ idle = true },
			},
		},
		{
			line = 159,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 9 },
				{ words = { "i$" } },
				{ words = { "will$" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 160,
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 9 },
				{ words = { "no" } },
			},
			actions = {
				{ say = "Your neglection of love hurts my heart. Leave now!" },
				{ idle = true },
			},
		},
	},
}))

npc:register()
