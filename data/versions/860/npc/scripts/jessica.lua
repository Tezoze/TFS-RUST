-- 8.60 jeweller and banker Jessica (Svargrond), not in the 7.72 data. Dialogue from
-- TibiaWiki "Jessica/Transcripts" rev 300840 (2010-06-01); goods from "Jessica" rev 318364.
-- Hand-written for the 8.60 overlay; placed by a newer map (docs/860/BANK_860.md).
-- No 2010 farewell to a vanishing player or busy line: the farewell is her "bye" answer,
-- the busy line the 7.72 bankers'. Appearance: TFS 8.60 datapack (looks only).

local npc = NpcType("Jessica")
npc:appearance({ lookType = 140, lookHead = 114, lookBody = 16, lookLegs = 18, lookFeet = 33, lookAddons = 1 })
npc:movement({ radius = 2, speed = 10 })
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
			{ say = "Greetings stranger. Let me know if you want to trade gems or jewellery. I am also the local bank contact." },
		},
	},
	{
		when = {
			{ situation = "address" },
			{ words = { "hi$" } },
			{ select = true },
		},
		actions = {
			{ say = "Greetings stranger. Let me know if you want to trade gems or jewellery. I am also the local bank contact." },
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
			{ say = "Good bye." },
		},
	},
	{
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Good bye." },
			{ idle = true },
		},
	},
	{
		when = {
			{ words = { "farewell" } },
		},
		actions = {
			{ say = "Good bye." },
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
			{ say = "My name is Jessica." },
		},
	},
	{
		when = {
			{ words = { "job" } },
		},
		actions = {
			{ say = "I sell jewellery and serve as the local bank contact." },
		},
	},
	{
		when = {
			{ words = { "jewellery" } },
		},
		actions = {
			{ say = "Currently you can purchase wedding rings, golden amulets, and ruby necklaces. We also buy gold ingots." },
		},
	},
	{
		when = {
			{ words = { "jewelry" } },
		},
		actions = {
			{ say = "Currently you can purchase wedding rings, golden amulets, and ruby necklaces. We also buy gold ingots." },
		},
	},
	{
		when = {
			{ words = { "money" } },
		},
		actions = {
			{ say = "We can change money for you. You can also access your bank account." },
		},
	},
	{
		when = {
			{ words = { "bored" } },
		},
		actions = {
			{ say = "Okay okay, no need to be rude! It seems you are already know everything." },
		},
	},
	{
		when = {
			{ words = { "advanced" } },
		},
		actions = {
			{ say = "Renting a house has never been this easy. Simply make a bid for an auction. We will check immediately if you have enough money ..." },
			{ say = "Please keep in mind that the sum you have used to bid will be unavailable unless somebody places a higher bid. Once you have acquired a house the rent will be charged automatically from your bank account every month." },
		},
	},
	{
		when = {
			{ words = { "mission" } },
		},
		actions = {
			{ say = "I don't have anything to do for you." },
		},
	},
	{
		when = {
			{ words = { "task" } },
		},
		actions = {
			{ say = "I don't have anything to do for you." },
		},
	},
	{
		when = {
			{ words = { "king" } },
		},
		actions = {
			{ say = "The king in Thais works for the Venorean trade barons. I can't imagine what sinister ideas they might implant into his mind right now." },
		},
	},
	{
		when = {
			{ words = { "gods" } },
		},
		actions = {
			{ say = "The gods only help those who help themselves." },
		},
	},
	{
		when = {
			{ words = { "druid" } },
		},
		actions = {
			{ say = "We had hardly any assistance from the druids here. I think that's more than suspicious ..." },
			{ say = "There might be some agent from Venore who has been infiltrated into their ranks. It is also possible that these treehuggers were  bribed with a handful of acorns. Who knows!" },
		},
	},
	{
		when = {
			{ words = { "ferumbras" } },
		},
		actions = {
			{ say = "There are enough heroes around to take care of those obvious threats." },
		},
	},
	{
		when = {
			{ words = { "edron" } },
		},
		actions = {
			{ say = "All Thaian colonies are in the firm grip of the schemes of Venorean trade barons." },
		},
	},
	{
		when = {
			{ words = { "svargrond" } },
		},
		actions = {
			{ say = "This wannabe city full of hardly civilised barbarians is a dangerous mixture. It takes little for the Venorean agents to cause havoc here." },
		},
	},
	{
		when = {
			{ words = { "venore" } },
		},
		actions = {
			{ say = "The trade barons are the worst enemies one can have. They have their hidden agents everywhere and murder and treachery are natural to them." },
		},
	},
	{
		when = {
			{ words = { "dwarf" } },
		},
		actions = {
			{ say = "There is a mine but no dwarfs. What do they know what we don't, I ask you? I am convinced they know that Venore will make anyone suffer that is trying to claim these mines." },
		},
	},
	{
		when = {
			{ words = { "elf" } },
		},
		actions = {
			{ say = "The elves are not interested in our problems at all." },
		},
	},
	{
		when = {
			{ words = { "chakoya" } },
		},
		actions = {
			{ say = "We have never ever seen one here. Instead of talking about far-off chakoyas, they should concentrate on REAL threats like the Venoreans." },
		},
	},
	{
		when = {
			{ words = { "yeti" } },
		},
		actions = {
			{ say = "There are no yetis. That's just another story to draw off our attention from what is really happening." },
		},
	},
	{
		when = {
			{ words = { "cult" } },
		},
		actions = {
			{ say = "Spare me with that cult stories. This was no cult but some Venorean agents who were heading to their hired barbarians which had occupied our mines." },
		},
	},
	{
		when = {
			{ words = { "talon" } },
		},
		actions = {
			{ say = "We don't trade with them." },
		},
	},
	{
		when = {
			{ words = { "jarl" } },
		},
		actions = {
			{ say = "The local chieftain does nothing to help us. It would be so easy for him to drive those other barbarians away from the mines. I suspect he was bribed to remain inactive by agents of Venore." },
		},
	},
	{
		when = {
			{ words = { "barbarians" } },
		},
		actions = {
			{ say = "Those are simple people. Sadly, they have been influenced by others." },
		},
	},
	{
		when = {
			{ words = { "mines" } },
		},
		actions = {
			{ say = "How convenient for Venore that we lost control over the mines. And isn't it also convenient for Venore that Carlin seems to lack interest to recapture the mines. I'd say that smells like conspiracy." },
		},
	},
	{
		when = {
			{ words = { "shamans" } },
		},
		actions = {
			{ say = "I can't say that I trust these fellows." },
		},
	},
	{
		when = {
			{ words = { "chyll" } },
		},
		actions = {
			{ say = "That belongs to some superstitious belief of the locals." },
		},
	},
	{
		when = {
			{ words = { "nibelor" } },
		},
		actions = {
			{ say = "Some mysterious isle which was hardly seen by any outsider. I wonder what's happening there in all that secrecy." },
		},
	},
	{
		when = {
			{ words = { "serpents" } },
		},
		actions = {
			{ say = "The sea serpents were surely the work of Venore. They are the only ones that are unscrupulous enough to execute such a plan. Their disappearance was just part of some conspiracy to lure us here for some reason ..." },
			{ say = "I am only wondering how the Venoreans managed to lure that many serpents to the north." },
		},
	},
	{
		when = {
			{ words = { "how" } },
			{ words = { "are" } },
			{ words = { "you" } },
		},
		actions = {
			{ say = "I am fine. Odd that you ask though ... I hope you are not up to something." },
		},
	},
})
NpcAppendRules(rules, NpcCatalogs["bank-800"])
NpcAppendRules(rules, NpcCatalogs["gen-bank"])
npc:shop({
	items = {
		{ id = 3004, buy = 990, sell = 100 }, -- sells Wedding Ring 990 gp; buys Wedding Ring 100 gp
		{ id = 3013, buy = 6600 }, -- sells Golden Amulet 6,600 gp
		{ id = 3016, buy = 3560 }, -- sells Ruby Necklace 3,560 gp
		{ id = 3026, buy = 320, sell = 160 }, -- sells White Pearl 320 gp; buys White Pearl 160 gp
		{ id = 3027, buy = 560, sell = 280 }, -- sells Black Pearl 560 gp; buys Black Pearl 280 gp
		{ id = 3028, buy = 600, sell = 300 }, -- sells Small Diamond 600 gp; buys Small Diamond 300 gp
		{ id = 3029, buy = 500, sell = 250 }, -- sells Small Sapphire 500 gp; buys Small Sapphire 250 gp
		{ id = 3030, buy = 500, sell = 250 }, -- sells Small Ruby 500 gp; buys Small Ruby 250 gp
		{ id = 3032, buy = 500, sell = 250 }, -- sells Small Emerald 500 gp; buys Small Emerald 250 gp
		{ id = 3033, buy = 400, sell = 200 }, -- sells Small Amethyst 400 gp; buys Small Amethyst 200 gp
		{ id = 5805, buy = 5000 }, -- sells Golden Goblet 5000 gp
		{ id = 5806, buy = 3000 }, -- sells Silver Goblet 3000 gp
		{ id = 5807, buy = 2000 }, -- sells Bronze Goblet 2000 gp
		{ id = 9058, sell = 5000 }, -- buys Gold Ingot 5,000 gp
		{ id = 20281, sell = 3000 }, -- buys Giant Shimmering Pearl (Brown) 3,000 gp
		{ id = 20282, sell = 3000 }, -- buys Giant Shimmering Pearl (Green) 3,000 gp
	},
})

npc:dialogue(NpcDialogue({
	policy = "queued_single_focus",
	rules = rules,
}))

npc:register()
