-- 7.4 spell teachers ask for a magic level instead of a level, and six spells cost another
-- price (docs/740.md).
--
-- Like `shops_740.lua` this wraps `NpcDialogue` instead of copying 34 scripts. In an NPC that
-- teaches spells it
--  * compares the magic level where 7.72 compares the level (`spellLevel` gives the magic level
--    in 7.4),
--  * rebuilds the "For level 8 I have ..." lists from the magic levels below, and
--  * says "magic level" where 7.72 says "level".
-- The 7.4 wording of these lines is not known; the 7.72 lines are adapted.

-- `shops_740.lua` sorts first and sets `NpcDialogue` anew on every load, so this never wraps
-- itself on a reload.
local nextDialogue = NpcDialogue

-- Magic level of the spells the teachers list. `npc_spells_740.rs` checks it against the spells.
local MAGIC_LEVEL = {
	["Find Person"] = 0, ["Light"] = 0, ["Food"] = 0,
	["Light Healing"] = 1, ["Light Magic Missile"] = 1,
	["Antidote"] = 2, ["Intense Healing"] = 2, ["Poison Field"] = 2, ["Conjure Arrow"] = 2,
	["Great Light"] = 3, ["Fire Field"] = 3, ["Heavy Magic Missile"] = 3,
	["Magic Shield"] = 4, ["Intense Healing Rune"] = 4,
	["Antidote Rune"] = 5, ["Energy Field"] = 5, ["Fireball"] = 5, ["Poisoned Arrow"] = 5,
	["Destroy Field"] = 6,
	["Fire Wave"] = 7,
	["Ultimate Healing"] = 8,
	["Great Fireball"] = 9, ["Firebomb"] = 9,
	["Convince Creature"] = 10, ["Energy Beam"] = 10, ["Creature Illusion"] = 10,
	["Explosive Arrow"] = 10,
	["Chameleon"] = 11, ["Poison Wall"] = 11, ["Ultimate Healing Rune"] = 11,
	["Explosion"] = 12,
	["Fire Wall"] = 13,
	["Great Energy Beam"] = 14,
	["Invisible"] = 15,
	["Summon Creature"] = 16,
	["Energy Wall"] = 18,
	["Energy Wave"] = 20,
	["Sudden Death"] = 25,
}

-- SpellNr -> 7.4 price, where it differs.
local PRICE = {
	[7] = 200, -- Light Magic Missile, 500 in 7.72
	[8] = 600, -- Heavy Magic Missile, 1500
	[12] = 1300, -- Convince Creature, 800
	[30] = 350, -- Destroy Field, 700
	[42] = 150, -- Food, 300
	[45] = 1000, -- Invisible, 2000
}

local function copy(value)
	if type(value) ~= "table" then
		return value
	end
	local out = {}
	for k, v in pairs(value) do
		out[k] = copy(v)
	end
	return out
end

local function teaches(rules)
	for _, rule in ipairs(rules) do
		for _, action in ipairs(rule.actions or {}) do
			if action.teachSpell then
				return true
			end
		end
	end
	return false
end

local function sayOf(rule)
	for _, action in ipairs(rule.actions or {}) do
		if type(action.say) == "string" then
			return action
		end
	end
	return nil
end

-- "a, b and c"
local function joined(list)
	if #list == 1 then
		return tostring(list[1])
	end
	return table.concat(list, ", ", 1, #list - 1) .. " and " .. list[#list]
end

-- The topic a list rule belongs to: Asrak, Razan and Shalmar teach two vocations.
local function topicOf(rule)
	for _, p in ipairs(rule.when or {}) do
		if type(p.expr) == "table" and p.expr.session == "topic" then
			return p.rhs
		end
	end
	return nil
end

-- The number word of a rule that lists the spells of one level.
local function levelWord(rule)
	local action = sayOf(rule)
	if not action or not action.say:find("or level %d+ .-'") then
		return nil
	end
	for _, p in ipairs(rule.when or {}) do
		if type(p.words) == "table" and #p.words == 1 and p.words[1]:find("^%d+%$$") then
			return p
		end
	end
	return nil
end

-- One list rule per magic level, made from the first 7.72 list rule of the topic.
local function listRules(model, names)
	local levels, byLevel = {}, {}
	for _, name in ipairs(names) do
		local level = MAGIC_LEVEL[name]
		if not level then
			error("no 7.4 magic level for the spell '" .. name .. "'")
		end
		if not byLevel[level] then
			byLevel[level] = {}
			levels[#levels + 1] = level
		end
		table.insert(byLevel[level], "'" .. name .. "'")
	end
	table.sort(levels)
	local out = {}
	for _, level in ipairs(levels) do
		local rule = copy(model)
		levelWord(rule).words = { level .. "$" }
		local action = sayOf(rule)
		local head, middle, tail = action.say:match("^(.-)level %d+(.-)'.*'(.-)$")
		action.say = head .. "magic level " .. level .. middle .. joined(byLevel[level]) .. tail
		out[#out + 1] = rule
	end
	return out, levels
end

-- The line a teacher says about levels, with `levels` the magic levels of the topic.
local function talk(say, levels)
	if levels then
		local first, last = levels[1], levels[#levels]
		say = say:gsub("for this level(.-) for many levels from %d+ to %d+",
			"for this magic level%1 for many magic levels from " .. first .. " to " .. last)
		say = say:gsub("for this level(.-) for many(.-)from %d+ to %d+",
			"for this magic level%1 for many%2from " .. first .. " to " .. last)
		local head = say:match("^(.-nly spells for )level %d")
		if head then
			say = head .. "magic level " .. joined(levels) .. say:match("%.*$")
		end
	end
	say = say:gsub("which level", "which magic level"):gsub("Which level", "Which magic level")
	return (say:gsub("level %%A", "magic level %%A"))
end

local function rules740(rules)
	-- 1. The spells and the first list rule of each topic.
	local lists = {}
	for _, rule in ipairs(rules) do
		if levelWord(rule) then
			local topic = topicOf(rule)
			local list = lists[topic]
			if not list then
				list = { model = rule, names = {} }
				lists[topic] = list
			end
			for name in sayOf(rule).say:gmatch("'([^']+)'") do
				table.insert(list.names, name)
			end
		end
	end
	for _, list in pairs(lists) do
		list.rules, list.levels = listRules(list.model, list.names)
	end

	-- 2. The rules, with the new lists in place of the old ones.
	local out = {}
	for _, rule in ipairs(rules) do
		local list = lists[topicOf(rule)]
		if levelWord(rule) then
			if rule == list.model then
				for _, r in ipairs(list.rules) do
					out[#out + 1] = r
				end
			end
		else
			rule = copy(rule)
			for _, p in ipairs(rule.when or {}) do
				if type(p.expr) == "table" and p.expr.level and type(p.rhs) == "table" and p.rhs.spellLevel then
					p.expr = { magicLevel = true }
				end
			end
			local spell
			for _, action in ipairs(rule.actions or {}) do
				if type(action.set) == "table" and action.set.var == "type" then
					spell = action.set.value
				end
				if type(action.say) == "string" then
					action.say = talk(action.say, list and list.levels)
				end
			end
			if PRICE[spell] then
				for _, action in ipairs(rule.actions) do
					if type(action.set) == "table" and action.set.var == "price" then
						action.set.value = PRICE[spell]
					end
				end
			end
			out[#out + 1] = rule
		end
	end
	return out
end

function NpcDialogue(spec)
	if type(spec) == "table" and type(spec.rules) == "table" and teaches(spec.rules) then
		local out = {}
		for k, v in pairs(spec) do
			out[k] = v
		end
		out.rules = rules740(spec.rules)
		spec = out
	end
	return nextDialogue(spec)
end
