-- 8.60 Brewster: data/npc/scripts/brewster.lua with the 8.5 divorce (TibiaWiki "Marriage"
-- rev 308874: 5,000 gold, both engraved wedding rings break; his lines are that page's
-- transcript, to a woman; a man hears the same offer without "There's no justice ... treated
-- badly."). Shared actions: data/versions/860/npc/lib/marriage.lua. Hand-written overlay;
-- keep in step with the base.

local npc = NpcType("Brewster")
npc:appearance({ lookType = 133, lookHead = 57, lookBody = 115, lookLegs = 115, lookFeet = 95 })
npc:movement({ radius = 2, speed = 2 })
npc:health(100)
npc:sex(1)
npc:race(1)

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = {
		{
			line = 13,
			when = {
				{ situation = "address" },
				{ words = { "hello$" } },
				{ select = true },
			},
			actions = {
				{ say = "G...greetings <hicks>." },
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
			line = 18,
			when = {
				{ situation = "busy" },
				{ words = { "hello$" } },
				{ select = true },
			},
			actions = {
				{ say = "Uh? Gimme a break. As you can see there's another one first." },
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
				{ words = { "hiho$" } },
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
				{ say = "Bye ... and now I'll have a quick drink." },
			},
		},
		{
			when = {
				{ words = { "divorce" } },
			},
			actions = {
				{ custom = "divorce_start" },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1301 },
				{ words = { "yes" } },
				{ property = "female" },
			},
			actions = {
				{ say = "There's no justice in the world when a pretty lady like yourself is treated badly. <hicks> Not that I have a special connection to the Gods or anything <hicks> - but I can arrange your d... divorce, if that is what you wish. <hicks> Do you?" },
				{ set = { var = "topic", value = 1302 } },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1301 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "<hicks> Not that I have a special connection to the Gods or anything <hicks> - but I can arrange your d... divorce, if that is what you wish. <hicks> Do you?" },
				{ set = { var = "topic", value = 1302 } },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1302 },
				{ words = { "yes" } },
			},
			actions = {
				{ say = "Hm. You see, uh... I would do it for free, but <hicks> I could in fact use some cash. Do me a favour and 'donate' 5000 gold coins so I can buy some, uhm... bibles. Then I'll do the rest. <hicks> What do you say?" },
				{ set = { var = "topic", value = 1303 } },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = "=", rhs = 1303 },
				{ words = { "yes" } },
			},
			actions = {
				{ custom = "divorce" },
			},
		},
		{
			when = {
				{ expr = { session = "topic" }, op = ">=", rhs = 1301 },
				{ expr = { session = "topic" }, op = "<=", rhs = 1303 },
			},
			actions = {
				{ set = { var = "topic", value = 0 } },
			},
		},
		{
			line = 24,
			when = {
				{ words = { "bye" } },
			},
			actions = {
				{ say = "Exactly! <hicks>" },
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
				{ say = "I am a priest. <hicks> The worldly representative of the gods so to speak. <hicks> Not that I would say such a thing of course. <hicks> This would be vanity after all." },
			},
		},
		{
			line = 27,
			when = {
				{ words = { "name" } },
			},
			actions = {
				{ say = "I am ... ah, yes, Brewster. That's me, my name I mean <hicks>." },
			},
		},
		{
			line = 28,
			when = {
				{ words = { "time" } },
			},
			actions = {
				{ say = "Uhm ... Uh ... No idea, sorry." },
			},
		},
		{
			line = 29,
			when = {
				{ words = { "temple" } },
			},
			actions = {
				{ say = "Hehe! <hicks> Well if you call this hut a temple you are not a devoted churchgoer I guess. But never mind, I won't tell anyone and the gods know it anyway ... if they care." },
			},
		},
		{
			line = 30,
			when = {
				{ words = { "king" } },
			},
			actions = {
				{ say = "Ah the king, how lucky he must be - being the ruler of this lovely little piece of dirt here. Hehe." },
			},
		},
		{
			line = 31,
			when = {
				{ words = { "venore" } },
			},
			actions = {
				{ say = "Venore, Venore, city of splendour. Hm, the best thing about that city is its brewery." },
			},
		},
		{
			line = 32,
			when = {
				{ words = { "thais" } },
			},
			actions = {
				{ say = "Thais!! My beloved hometown! Oh how I miss my good, old Thais." },
			},
		},
		{
			line = 33,
			when = {
				{ words = { "carlin" } },
			},
			actions = {
				{ say = "Ha! That's probably even worse than this dump of a jungle here that they call a colony." },
			},
		},
		{
			line = 34,
			when = {
				{ words = { "edron" } },
			},
			actions = {
				{ say = "They would never appoint a priest of such a low rank like me to Edron." },
			},
		},
		{
			line = 35,
			when = {
				{ words = { "jungle" } },
			},
			actions = {
				{ say = "This jungle must be the way of the gods to give us mortals a taste of hell <hicks>." },
			},
		},
		{
			line = 36,
			when = {
				{ words = { "gods" } },
			},
			actions = {
				{ say = "Oh come on, just leave me alone. <hicks> Read a book to find out more." },
			},
		},
		{
			line = 38,
			when = {
				{ words = { "tibia" } },
			},
			actions = {
				{ say = "If Tibia is a fallen god, make your guess what bodypart you are on now. <hicks> I have my assumptions ... but I won't tell. Hehe." },
			},
		},
		{
			line = 40,
			when = {
				{ words = { "kazordoon" } },
			},
			actions = {
				{ say = "The dwarves I met can't stop to praise the dwarven beer. That wakes the urge in me to ... uhm spread the word of our gods in that city of Kazordoon." },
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
				{ words = { "dwarfs" } },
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
				{ say = "Was never there <hicks> For all what I have heard it's not that much different from this ugly little settlement." },
			},
		},
		{
			line = 44,
			when = {
				{ words = { "elves" } },
			},
			actions = {
				{ say = "After being in that jungle for a while, I can't trust people that love trees anymore." },
			},
		},
		{
			line = 45,
			when = {
				{ words = { "elfs" } },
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
				{ say = "The teachings of our temple counts little on this continent. I think it's a sign from the gods to abandon it. But why should anyone listen to poor old Brewster?" },
			},
		},
		{
			line = 47,
			when = {
				{ words = { "ankrahmun" } },
			},
			actions = {
				{ say = "Just to think about this cursed town and its inhabitants makes me shiver. I better take a quick drink to forget about it." },
			},
		},
		{
			line = 48,
			when = {
				{ words = { "ferumbras" } },
			},
			actions = {
				{ say = "<hicks> Oh well, he is just that what I'd expect next in all my misery." },
			},
		},
		{
			line = 49,
			when = {
				{ words = { "excalibug" } },
			},
			actions = {
				{ say = "Who knows if it is real or just some myth? <hicks> And who cares at all?" },
			},
		},
		{
			line = 51,
			when = {
				{ words = { "apes" } },
			},
			actions = {
				{ say = "They don't believe me but I have seen them. There are pink apes! They come when I am sleeping and try to steal my beer and wine <hicks>." },
			},
		},
		{
			line = 52,
			when = {
				{ words = { "lizard" } },
			},
			actions = {
				{ say = "They usually stay away from here so who cares?" },
			},
		},
		{
			line = 53,
			when = {
				{ words = { "dworcs" } },
			},
			actions = {
				{ say = "Heard enough of them to dislike them." },
			},
		},
		{
			line = 55,
			when = {
				{ words = { "cough" } },
				{ words = { "syrup" } },
			},
			actions = {
				{ say = "The only person who might have some cough syrup is this druid Ustan. You find him in the tavern. Hmmm the tavern ... <hicks>" },
			},
		},
		{
			line = 58,
			when = {
				{ words = { "help" } },
				{ expr = { hp = true }, op = "<", rhs = 40 },
				{ select = true },
			},
			actions = {
				{ say = "You are hurt my child. I will heal your wounds." },
				{ hp = 40 },
				{ effectOpp = 13 },
			},
		},
		{
			line = 59,
			when = {
				{ words = { "help" } },
				{ expr = { poison = true }, op = ">", rhs = 0 },
				{ select = true },
			},
			actions = {
				{ say = "You are poisoned my child. I will help you." },
				{ poison = { cycles = 0, param = 0 } },
				{ effectOpp = 14 },
			},
		},
		{
			line = 60,
			when = {
				{ words = { "help" } },
				{ expr = { burning = true }, op = ">", rhs = 0 },
				{ select = true },
			},
			actions = {
				{ say = "You are burning my child. I will help you." },
				{ burning = { cycles = 0, param = 0 } },
				{ effectOpp = 15 },
			},
		},
		{
			line = 62,
			when = {
				{ words = { "heal$" } },
				{ expr = { burning = true }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "You are burning. I will help you." },
				{ burning = { cycles = 0, param = 0 } },
				{ effectOpp = 15 },
			},
		},
		{
			line = 63,
			when = {
				{ words = { "heal$" } },
				{ expr = { poison = true }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "You are poisoned. I will help you." },
				{ poison = { cycles = 0, param = 0 } },
				{ effectOpp = 14 },
			},
		},
		{
			line = 64,
			when = {
				{ words = { "heal$" } },
				{ expr = { hp = true }, op = "<", rhs = 40 },
			},
			actions = {
				{ say = "You are looking really bad. Let me heal your wounds." },
				{ hp = 40 },
				{ effectOpp = 13 },
			},
		},
		{
			line = 66,
			when = {
				{ words = { "heal$" } },
				{ property = "pvpenforced" },
			},
			actions = {
				{ say = "You aren't looking that bad." },
			},
		},
		{
			line = 67,
			when = {
				{ words = { "heal$" } },
			},
			actions = {
				{ say = "You aren't looking that bad. Sorry, I can't help you. But if you are looking for additional protection you should go on the pilgrimage of ashes." },
			},
		},
		{
			line = 70,
			when = {
				{ words = { "blessing" } },
				{ property = "pvpenforced" },
				{ select = true },
			},
			actions = {
				{ say = "The vital force of this world is waning. There are no more blessings available on this world." },
			},
		},
		{
			line = 71,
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
			line = 72,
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
			line = 74,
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
			line = 75,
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
			line = 76,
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
			line = 77,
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
			line = 78,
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
			line = 79,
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
			line = 80,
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
			line = 81,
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
			line = 82,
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
			line = 83,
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
			line = 86,
			when = {
				{ words = { "pilgrimage" } },
			},
			actions = {
				{ say = "Whenever you receive a lethal wound your vital force is damaged. Each one of the five blessings will reduce this damage." },
			},
		},
		{
			line = 87,
			when = {
				{ words = { "ashes" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 88,
			when = {
				{ words = { "blessing" } },
			},
			actions = {
				{ say = "There are five different blessings available in five sacred places. These blessings are: the spiritual shielding, the spark of the phoenix, the embrace of Tibia, the fire of the suns and the wisdom of solitude." },
			},
		},
		{
			line = 89,
			when = {
				{ words = { "sacred" } },
				{ words = { "places" } },
			},
			actions = {
				{ say = "Just tell me in which of the five blessings you are interested." },
			},
		},
		{
			line = 91,
			when = {
				{ words = { "spiritual" } },
				{ expr = { questValue = 104 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I see you have received the spiritual shielding in the whiteflower temple south of Thais." },
			},
		},
		{
			line = 92,
			when = {
				{ words = { "shielding" } },
				{ expr = { questValue = 104 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 93,
			when = {
				{ words = { "spiritual" } },
			},
			actions = {
				{ say = "You can receive the spiritual shielding in the whiteflower temple south of Thais." },
			},
		},
		{
			line = 94,
			when = {
				{ words = { "shielding" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 96,
			when = {
				{ words = { "spark" } },
				{ expr = { questValue = 102 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can sense that the spark of the phoenix has already been given to you by the dwarven priests of earth and fire in Kazordoon." },
			},
		},
		{
			line = 97,
			when = {
				{ words = { "phoenix" } },
				{ expr = { questValue = 102 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 98,
			when = {
				{ words = { "spark" } },
			},
			actions = {
				{ say = "The spark of the phoenix is given by the dwarven priests of earth and fire in Kazordoon." },
			},
		},
		{
			line = 99,
			when = {
				{ words = { "phoenix" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 101,
			when = {
				{ words = { "embrace" } },
				{ expr = { questValue = 105 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can sense the druids north of Carlin have provided you with the embrace of Tibia." },
			},
		},
		{
			line = 102,
			when = {
				{ words = { "embrace" } },
			},
			actions = {
				{ say = "The druids north of Carlin can provide you with the embrace of Tibia." },
			},
		},
		{
			line = 104,
			when = {
				{ words = { "fire" } },
				{ words = { "suns" } },
				{ expr = { questValue = 103 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can see you have received the blessing of the two suns in the suntower near Ab'Dendriel." },
			},
		},
		{
			line = 105,
			when = {
				{ words = { "suns" } },
				{ expr = { questValue = 103 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 106,
			when = {
				{ words = { "fire" } },
				{ words = { "suns" } },
			},
			actions = {
				{ say = "Ask for the blessing of the two suns in the suntower near Ab'Dendriel ." },
			},
		},
		{
			line = 107,
			when = {
				{ words = { "suns" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 109,
			when = {
				{ words = { "wisdom" } },
				{ expr = { questValue = 101 }, op = ">", rhs = 0 },
			},
			actions = {
				{ say = "I can sense you have already talked to the hermit Eremo on the isle of Cormaya and received this blessing." },
			},
		},
		{
			line = 110,
			when = {
				{ words = { "solitude" } },
				{ expr = { questValue = 101 }, op = ">", rhs = 0 },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
		{
			line = 111,
			when = {
				{ words = { "wisdom" } },
			},
			actions = {
				{ say = "Talk to the hermit Eremo on the isle of Cormaya about this blessing." },
			},
		},
		{
			line = 112,
			when = {
				{ words = { "solitude" } },
			},
			actions = {
				{ repeatPrevious = true },
			},
		},
	},
}))

npc:register()
