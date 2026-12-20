-- 7.9 banker (8.0 and 8.60): data/npc/scripts/ferks.lua plus the bank account (catalog
-- bank_800, docs/860/BANK_860.md). Hand-written overlay; keep in step with the base script.

local npc = NpcType("Ferks")
npc:appearance({ lookType = 128, lookHead = 78, lookBody = 52, lookLegs = 118, lookFeet = 115 })
npc:movement({ radius = 0, speed = 2 })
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
			{ say = "A good day to you." },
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
			{ say = "Wait, please." },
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
			{ say = "Good bye." },
		},
	},
	{
		line = 24,
		when = {
			{ words = { "bye" } },
		},
		actions = {
			{ say = "Good bye." },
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
			{ say = "I am a banker, my job is to exchange coins." },
		},
	},
	{
		line = 27,
		when = {
			{ words = { "name" } },
		},
		actions = {
			{ say = "My name is Ferks <bows slightly>." },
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
	{
		line = 29,
		when = {
			{ words = { "king" } },
		},
		actions = {
			{ say = "His royal highness might visit this little but promising community one day if we develop well." },
		},
	},
	{
		line = 30,
		when = {
			{ words = { "venore" } },
		},
		actions = {
			{ say = "Our city and society could be a role model for all Tibians." },
		},
	},
	{
		line = 31,
		when = {
			{ words = { "thais" } },
		},
		actions = {
			{ say = "Thais is still a power that must be taken into account. Power is not everything of course." },
		},
	},
	{
		line = 32,
		when = {
			{ words = { "carlin" } },
		},
		actions = {
			{ say = "Carlin is nothing but a nuisance." },
		},
	},
	{
		line = 33,
		when = {
			{ words = { "edron" } },
		},
		actions = {
			{ say = "Edron has little to offer. It's overestimated. Let those silly knights have it. In the end it will be us who clean up the mess and bring order into the chaos that will be left when they finally leave." },
		},
	},
	{
		line = 34,
		when = {
			{ words = { "jungle" } },
		},
		actions = {
			{ say = "This jungle is dangerous. The more area we can finally cultivate, the better. Only if we chop and burn enough of it down and create new farmland, we can build a new centre of commerce." },
		},
	},
	{
		line = 36,
		when = {
			{ words = { "tibia" } },
		},
		actions = {
			{ say = "Sometimes I wonder why the gods don't put more effort into bringing us order but I am a banker, not a priest." },
		},
	},
	{
		line = 38,
		when = {
			{ words = { "kazordoon" } },
		},
		actions = {
			{ say = "Dwarves are disciplined people, which I appreciate." },
		},
	},
	{
		line = 39,
		when = {
			{ words = { "dwarves" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 40,
		when = {
			{ words = { "dwarfs" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 41,
		when = {
			{ words = { "ab'dendriel" } },
		},
		actions = {
			{ say = "Those elves are erratic and unreliable. They need to be taught some manners." },
		},
	},
	{
		line = 42,
		when = {
			{ words = { "elves" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 43,
		when = {
			{ words = { "elfs" } },
		},
		actions = {
			{ repeatPrevious = true },
		},
	},
	{
		line = 44,
		when = {
			{ words = { "darama" } },
		},
		actions = {
			{ say = "This wilderness and the dry desert need to be colonised by civilised people like us. We bring the light of order and prosperity to this continent." },
		},
	},
	{
		line = 45,
		when = {
			{ words = { "darashia" } },
		},
		actions = {
			{ say = "This town has little that we are interested in." },
		},
	},
	{
		line = 46,
		when = {
			{ words = { "ankrahmun" } },
		},
		actions = {
			{ say = "I have to admit that I somehow admire the strong guidance of this pharao. Most fail to acknowledge that his subjects are in need of such a strict leadership." },
		},
	},
	{
		line = 47,
		when = {
			{ words = { "ferumbras" } },
		},
		actions = {
			{ say = "A servant of chaos. I wonder why all the Thaian military power can't stop him for good." },
		},
	},
	{
		line = 48,
		when = {
			{ words = { "excalibug" } },
		},
		actions = {
			{ say = "A fictitious weapon is of no use at all." },
		},
	},
	{
		line = 49,
		when = {
			{ words = { "apes" } },
		},
		actions = {
			{ say = "They mindlessly attack our settlement to steal tools and everything else they get into their hairy hands." },
		},
	},
	{
		line = 50,
		when = {
			{ words = { "lizard" } },
		},
		actions = {
			{ say = "They live so far away in the jungle that we know only little of them. Perhaps this primitive race can be used in some way." },
		},
	},
	{
		line = 51,
		when = {
			{ words = { "dworcs" } },
		},
		actions = {
			{ say = "Evil little bastards they are." },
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
