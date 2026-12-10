-- Recording stand-ins for the TFS NPC system (npcsystem / NpcHandler / KeywordHandler /
-- StdModule / ShopModule / VoiceModule) and for Game.createNpcType. Running a TFS NPC
-- script against these records what it declares; nothing it does at talk time runs.

CONV = {
	npcType = {},
	messages = {},
	callbacks = {},
	shop = {},
	voices = {},
	greetWords = nil,
	farewellWords = nil,
	extraGreetWords = {},
	extraFarewellWords = {},
	greetNode = nil,
	root = nil,
	notes = {},
}

local function note(text)
	table.insert(CONV.notes, text)
end

-- Unknown globals (Storage.X.Y, helper functions, constants) become named symbols so
-- the script keeps loading; the emitter prints their names where they were used.
local Symbol = {}
local function symbol(name)
	return setmetatable({ __symbol = name }, Symbol)
end
Symbol.__index = function(t, k)
	return symbol(rawget(t, "__symbol") .. "." .. tostring(k))
end
Symbol.__call = function(t)
	return symbol(rawget(t, "__symbol") .. "()")
end
Symbol.__tostring = function(t)
	return rawget(t, "__symbol")
end
setmetatable(_G, {
	__index = function(_, k)
		return symbol(k)
	end,
})

-- TFS-pack StdModule travel discounts. `discount = 'postman'` takes 10 gold off for each
-- postman mission whose storage is 1 (Storage.postman.Mission01..Mission10).
DISCOUNTS = { postman = {} }
for i = 1, 10 do
	table.insert(DISCOUNTS.postman, { path = { "postman", string.format("Mission%02d", i) }, value = 1, amount = 10 })
end
-- A list of { quest, name, value, amount } (quest is nil while Storage is not loaded),
-- or false for a discount the converter does not know.
local function resolveDiscount(name)
	local def = type(name) == "string" and DISCOUNTS[name]
	if not def then
		return false
	end
	local out = {}
	for _, d in ipairs(def) do
		local q = rawget(_G, "Storage")
		for _, k in ipairs(d.path) do
			q = type(q) == "table" and rawget(q, k) or nil
		end
		table.insert(out, {
			quest = type(q) == "number" and q or nil,
			name = "Storage." .. table.concat(d.path, "."),
			value = d.value,
			amount = d.amount,
		})
	end
	return out
end

-- Keyword tree.
local Node = {}
Node.__index = Node
function Node.new(words, callback, params)
	params = params or {}
	if type(params) == "table" and params.discount ~= nil then
		params.__discounts = resolveDiscount(params.discount)
	end
	return setmetatable({ words = words, callback = callback, params = params, children = {} }, Node)
end
function Node:addChildKeyword(words, callback, params)
	local child = Node.new(words, callback, params)
	table.insert(self.children, child)
	return child
end
function Node:addChildKeywordNode(child)
	table.insert(self.children, child)
	return child
end
function Node:addAliasKeyword(words)
	local last = self.children[#self.children]
	if not last then
		note("addAliasKeyword with no keyword before it")
		return self
	end
	local alias = Node.new(words, last.callback, last.params)
	alias.children = last.children
	alias.aliasOf = last
	table.insert(self.children, alias)
	return alias
end
function Node:getParent()
	return self
end

-- Scripts that build nodes first and hang them later (addChildKeywordNode).
KeywordNode = {
	new = function(_, words, callback, params)
		return Node.new(words, callback, params)
	end,
}

KeywordHandler = {}
KeywordHandler.__index = KeywordHandler
function KeywordHandler:new()
	local handler = setmetatable({ root = Node.new({}, nil, {}) }, KeywordHandler)
	CONV.root = handler.root
	return handler
end
function KeywordHandler:getRoot()
	return self.root
end
function KeywordHandler:addKeyword(words, callback, params)
	return self.root:addChildKeyword(words, callback, params)
end
function KeywordHandler:addAliasKeyword(words)
	return self.root:addAliasKeyword(words)
end
-- Greet/farewell keywords. Children of the greet node answer right after the greeting.
function KeywordHandler:addGreetKeyword(words, params)
	CONV.greetWords = words
	if params and params.text then
		CONV.messages.greet = params.text
	end
	CONV.greetNode = CONV.greetNode or Node.new(words, nil, {})
	return CONV.greetNode
end
function KeywordHandler:addFarewellKeyword(words, params)
	CONV.farewellWords = words
	if params and params.text then
		CONV.messages.farewell = params.text
	end
	return Node.new(words, nil, {})
end
-- Spell teaching (compat helper): a keyword whose callback has to be ported by hand.
function KeywordHandler:addSpellKeyword(words, params)
	return self.root:addChildKeyword(words, "learnSpell", params)
end

MESSAGE_GREET = "greet"
MESSAGE_FAREWELL = "farewell"
MESSAGE_WALKAWAY = "walkaway"
MESSAGE_PLACEDINQUEUE = "queue"
MESSAGE_SENDTRADE = "sendtrade"
MESSAGE_ONCLOSESHOP = "closeshop"
CALLBACK_MESSAGE_DEFAULT = "onSay (CALLBACK_MESSAGE_DEFAULT)"
CALLBACK_GREET = "greet (CALLBACK_GREET)"
CALLBACK_FAREWELL = "farewell (CALLBACK_FAREWELL)"
CALLBACK_CREATURE_APPEAR = "appear (CALLBACK_CREATURE_APPEAR)"
CALLBACK_CREATURE_DISAPPEAR = "disappear (CALLBACK_CREATURE_DISAPPEAR)"
CALLBACK_ONTHINK = "think (CALLBACK_ONTHINK)"
CALLBACK_ONTRADEREQUEST = "trade request (CALLBACK_ONTRADEREQUEST)"
CALLBACK_ONBUY = "buy (CALLBACK_ONBUY)"
CALLBACK_ONSELL = "sell (CALLBACK_ONSELL)"

NpcHandler = {}
NpcHandler.__index = function(t, k)
	local v = rawget(NpcHandler, k)
	if v ~= nil then
		return v
	end
	-- onCreatureAppear, onThink, say, isFocused, ... : talk-time methods, never run here.
	return function() end
end
function NpcHandler:new(keywordHandler)
	return setmetatable({ keywordHandler = keywordHandler, topic = {} }, NpcHandler)
end
function NpcHandler:setMessage(kind, text)
	CONV.messages[kind] = text
end
function NpcHandler:setCallback(kind, fn)
	table.insert(CONV.callbacks, { kind = kind, fn = fn })
end
function NpcHandler:addModule(module)
	local voice = type(module) == "table" and rawget(module, "__voice")
	if voice then
		for _, v in ipairs(voice.voices or {}) do
			table.insert(CONV.voices, {
				text = v.text or v[1],
				interval = voice.interval,
				chance = voice.chance,
			})
		end
	end
end

StdModule = {
	say = "say",
	travel = "travel",
	bless = "bless",
	promotePlayer = "promote",
	learnSpell = "learnSpell",
	learnVocation = "learnVocation",
}
-- FocusModule: hi/hello and bye/farewell, plus any words added with addGreetMessage /
-- addFarewellMessage.
local Focus = {}
Focus.__index = function(t, k)
	local v = rawget(Focus, k)
	if v ~= nil then
		return v
	end
	return function() end
end
local function addWords(list, words)
	if type(words) == "table" then
		for _, w in ipairs(words) do
			table.insert(list, w)
		end
	elseif words ~= nil then
		table.insert(list, words)
	end
end
function Focus:addGreetMessage(words)
	addWords(CONV.extraGreetWords, words)
end
function Focus:addFarewellMessage(words)
	addWords(CONV.extraFarewellWords, words)
end
FocusModule = { new = function() return setmetatable({}, Focus) end }
VoiceModule = {
	new = function(_, voices, interval, chance)
		return { __voice = { voices = voices, interval = interval, chance = chance } }
	end,
}

local Shop = {}
Shop.__index = function(t, k)
	local v = rawget(Shop, k)
	if v ~= nil then
		return v
	end
	return function() end
end
function Shop:addBuyableItem(names, itemid, cost, subType, realName)
	table.insert(CONV.shop, { id = itemid, buy = cost, subType = subType, name = realName or (names and names[1]) })
end
function Shop:addBuyableItemContainer(names, container, itemid, cost, subType, realName)
	table.insert(CONV.shop, { id = itemid, buy = cost, subType = subType, name = realName or (names and names[1]) })
	note("addBuyableItemContainer: sold loose, without the container " .. tostring(container))
end
function Shop:addSellableItem(names, itemid, cost, realName)
	table.insert(CONV.shop, { id = itemid, sell = cost, name = realName or (names and names[1]) })
end
ShopModule = { new = function() return setmetatable({}, Shop) end }

-- Game.createNpcType / NpcType(...) style headers: remember the setters that matter.
local TypeRecorder = {}
TypeRecorder.__index = function(t, k)
	return function(self, ...)
		local args = { ... }
		CONV.npcType[k] = (#args <= 1) and args[1] or args
		return self
	end
end
local function newType(name)
	CONV.npcType.name = name
	return setmetatable({}, TypeRecorder)
end
Game = setmetatable({ createNpcType = function(name) return newType(name) end }, {
	__index = function(_, k)
		return symbol("Game." .. k)
	end,
})

function Position(x, y, z)
	return { x = x, y = y, z = z }
end
function msgcontains() return false end
function selfSay() end
function doNpcSetCreatureFocus() end
function setCurrentNpc() end
function getNpcCid() return 0 end

-- TFS data/lib string helpers that scripts call while loading.
function string.titleCase(str)
	return (str:gsub("(%a)([%w_']*)", function(first, rest)
		return first:upper() .. rest:lower()
	end))
end
