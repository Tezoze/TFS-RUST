-- 7.8 and 7.9: services an NPC gives while it is busy talking to someone else (8.0 only).
--
-- 7.8 (Aug 2006): "If a boat or carpet NPC is busy, players can say "Please bring me to city"
-- to be transported without waiting" (TibiaWiki "Updates/7.8"; the page was first written in
-- 2012, rev 453121, and today's rev 1002853 has the line; tibia.com news 394 "Changes in
-- Gameplay After the Update" is the source it cites). Travel is premium only ("Boat" rev
-- 126364, 2007-10).
-- 7.9 (Dec 2006): "All Healers will heal the character when BUSY" ("Updates/7.9" rev 128289,
-- 2007-11-20).
--
-- From 8.2 no NPC is ever busy (NPC channel), so 8.60 needs none of this and the lib stops
-- there. The 7.72 base is unchanged: it does not load this overlay.
--
-- Rather than copying every captain and healer into the overlay, this wraps `NpcDialogue`
-- and adds BUSY rules built from each NPC's own 7.72 rules, so prices, destinations, quest
-- discounts and texts stay the NPC's:
--  * Travel: a rule that sets a price and a topic on a destination word, followed by a
--    "yes" rule for that topic that takes the money and teleports, becomes
--    BUSY,"bring","me","to",<destination words>,<both rules' conditions>,! -> the "yes"
--    rule's actions with the price written in, without the Idle (the NPC keeps talking to
--    the player it is busy with). A blood-stained player gets the captain's own
--    "yes",PZBlock answer.
--  * Healing: the NPC's own BUSY,"heal$" rules, or a BUSY copy of its "heal$" rules when it
--    has none, for NPCs whose heal rules heal (hit points, burning, poison). 12 of the 7.72
--    healers have BUSY,"heal$" rules, but they come before BUSY,! -> Nop and a matching `!`
--    rule replaces any earlier match (crnonpl.cc react), so no healer healed while busy
--    before 7.9.
-- The new rules are selected in turn (most conditions first, as the NPC itself chooses
-- among them) and go before the NPC's first BUSY rule, so "One moment please" and the
-- queue stay as they were for everything else.

if (CLIENT_VERSION or 0) >= 820 then
	return
end

NpcBusy800 = NpcBusy800 or {}
-- Keep the engine constructor once: a reload of the NPC lib must not wrap the wrapper.
NpcBusy800.baseDialogue = NpcBusy800.baseDialogue or NpcDialogue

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

local function situationOf(rule)
	for _, p in ipairs(rule.when or {}) do
		if p.situation then
			return p.situation
		end
	end
	return "default"
end

local function isTopic(p)
	return type(p.expr) == "table" and p.expr.session == "topic"
end

local function topicIs(rule)
	for _, p in ipairs(rule.when or {}) do
		if isTopic(p) and p.op == "=" and type(p.rhs) == "number" then
			return p.rhs
		end
	end
	return nil
end

local function hasWord(rule, word)
	for _, p in ipairs(rule.when or {}) do
		if type(p.words) == "table" then
			for _, w in ipairs(p.words) do
				if w == word then
					return true
				end
			end
		end
	end
	return false
end

local function hasProperty(rule, name)
	for _, p in ipairs(rule.when or {}) do
		if p.property == name then
			return true
		end
	end
	return false
end

local function setValue(rule, var)
	for _, a in ipairs(rule.actions or {}) do
		if type(a.set) == "table" and a.set.var == var and type(a.set.value) == "number" then
			return a.set.value
		end
	end
	return nil
end

local function hasAction(rule, key)
	for _, a in ipairs(rule.actions or {}) do
		if a[key] ~= nil then
			return true
		end
	end
	return false
end

local function isPrice(v)
	return type(v) == "table" and v.session == "price"
end

-- A condition of `rule` with the session price replaced by `price`.
local function fixedCondition(p, price)
	local c = copy(p)
	if isPrice(c.rhs) then
		c.rhs = price
	end
	if isPrice(c.expr) then
		c.expr = price
	end
	return c
end

local function busyTravelRules(rules)
	local out = {}
	local pzRefusal
	for _, rule in ipairs(rules) do
		if situationOf(rule) == "default" and hasWord(rule, "yes") and hasProperty(rule, "pzblock")
			and not hasAction(rule, "teleport") then
			pzRefusal = pzRefusal or rule
		end
	end
	for _, offer in ipairs(rules) do
		local topic, price = setValue(offer, "topic"), setValue(offer, "price")
		if situationOf(offer) == "default" and topic and topic > 0 and price and not topicIs(offer) then
			for _, yes in ipairs(rules) do
				if topicIs(yes) == topic and hasWord(yes, "yes") and hasAction(yes, "teleport")
					and hasAction(yes, "deleteMoney") then
					local when = {
						{ situation = "busy" },
						{ words = { "bring" } },
						{ words = { "me" } },
						{ words = { "to" } },
					}
					for _, p in ipairs(offer.when) do
						if p.words then
							when[#when + 1] = copy(p)
						end
					end
					for _, p in ipairs(offer.when) do
						if not p.words and not p.select then
							when[#when + 1] = fixedCondition(p, price)
						end
					end
					for _, p in ipairs(yes.when) do
						if not p.words and not p.select and not isTopic(p) then
							when[#when + 1] = fixedCondition(p, price)
						end
					end
					local actions = {}
					for _, a in ipairs(yes.actions) do
						if a.idle or (type(a.set) == "table" and a.set.var == "topic") then
							-- busy: the NPC goes on with its partner
						elseif a.deleteMoney == true then
							actions[#actions + 1] = { deleteMoney = price }
						elseif type(a.say) == "string" then
							actions[#actions + 1] = { say = (a.say:gsub("%%P", tostring(price))) }
						else
							actions[#actions + 1] = copy(a)
						end
					end
					out[#out + 1] = { line = yes.line, when = when, actions = actions }
				end
			end
		end
	end
	if #out > 0 and pzRefusal then
		table.insert(out, 1, {
			line = pzRefusal.line,
			when = {
				{ situation = "busy" },
				{ words = { "bring" } },
				{ words = { "me" } },
				{ words = { "to" } },
				{ property = "pzblock" },
			},
			actions = copy(pzRefusal.actions),
			first = true,
		})
	end
	return out
end

local function isHealRule(rule)
	return (hasWord(rule, "heal$") or hasWord(rule, "heal")) and not topicIs(rule)
end

local function busyHealRules(rules)
	local busy, default = {}, {}
	for _, rule in ipairs(rules) do
		if isHealRule(rule) then
			local s = situationOf(rule)
			if s == "busy" then
				busy[#busy + 1] = rule
			elseif s == "default" and not hasAction(rule, "idle") then
				default[#default + 1] = rule
			end
		end
	end
	-- Only a healer: one of its heal rules heals (hit points, burning or poison).
	local heals = false
	for _, rule in ipairs(busy) do
		heals = heals or hasAction(rule, "hp") or hasAction(rule, "burning") or hasAction(rule, "poison")
	end
	for _, rule in ipairs(default) do
		heals = heals or hasAction(rule, "hp") or hasAction(rule, "burning") or hasAction(rule, "poison")
	end
	local out = {}
	if not heals then
		return out
	end
	if #busy > 0 then
		for _, rule in ipairs(busy) do
			local when = {}
			for _, p in ipairs(rule.when) do
				if not p.select then
					when[#when + 1] = copy(p)
				end
			end
			out[#out + 1] = { line = rule.line, when = when, actions = copy(rule.actions) }
		end
	else
		for _, rule in ipairs(default) do
			local when = { { situation = "busy" } }
			for _, p in ipairs(rule.when) do
				if not p.select then
					when[#when + 1] = copy(p)
				end
			end
			out[#out + 1] = { line = rule.line, when = when, actions = copy(rule.actions) }
		end
	end
	return out
end

-- Most conditions first, in file order among equals (the NPC's own choice among them).
local function ordered(list)
	for i, r in ipairs(list) do
		r.order = i
	end
	table.sort(list, function(a, b)
		if (a.first or false) ~= (b.first or false) then
			return a.first or false
		end
		if #a.when ~= #b.when then
			return #a.when > #b.when
		end
		return a.order < b.order
	end)
	for _, r in ipairs(list) do
		r.order, r.first = nil, nil
		r.when[#r.when + 1] = { select = true }
	end
	return list
end

-- The BUSY rules `rules` gains on 8.0, in the order they go before its first BUSY rule.
function NpcBusy800.rules(rules)
	local added = ordered(busyTravelRules(rules))
	for _, r in ipairs(ordered(busyHealRules(rules))) do
		added[#added + 1] = r
	end
	return added
end

function NpcBusy800.extend(spec)
	if type(spec) ~= "table" or type(spec.rules) ~= "table" then
		return spec
	end
	if spec.policy ~= nil and spec.policy ~= "queued_single_focus" then
		return spec
	end
	local added = NpcBusy800.rules(spec.rules)
	if #added == 0 then
		return spec
	end
	local at = #spec.rules + 1
	for i, rule in ipairs(spec.rules) do
		if situationOf(rule) == "busy" then
			at = i
			break
		end
	end
	local rules = {}
	for i = 1, at - 1 do
		rules[#rules + 1] = spec.rules[i]
	end
	for _, r in ipairs(added) do
		rules[#rules + 1] = r
	end
	for i = at, #spec.rules do
		rules[#rules + 1] = spec.rules[i]
	end
	local out = {}
	for k, v in pairs(spec) do
		out[k] = v
	end
	out.rules = rules
	return out
end

function NpcDialogue(spec)
	return NpcBusy800.baseDialogue(NpcBusy800.extend(spec))
end
