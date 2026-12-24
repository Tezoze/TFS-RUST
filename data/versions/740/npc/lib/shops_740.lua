-- 7.4 NPCs neither sell, buy nor give away the wands and rods of 7.6, and magic shops sell
-- blank runes only. Worms are new in 7.5, so no NPC sells those either (docs/740.md).
--
-- The shop rules come from the `gen_t_wands_*` and `gen_t_runes_*` catalogs, which are empty in
-- this overlay.
-- What is left sits in the NPCs' own scripts: the free first wand or rod, Haroun and Yaman
-- buying them, and a few lines of talk. Rather than copying each script, this wraps
-- `NpcDialogue`, drops the rules that hand over or price one of the ten items, and corrects
-- the talk. Wyda's wooden spellwand is older than 7.6 and stays.

NpcShops740 = NpcShops740 or {}
-- Keep the engine constructor once: a reload of the NPC lib must not wrap the wrapper.
NpcShops740.baseDialogue = NpcShops740.baseDialogue or NpcDialogue

local WANDS = {
	[3065] = true, [3066] = true, [3067] = true, [3069] = true, [3070] = true,
	[3071] = true, [3072] = true, [3073] = true, [3074] = true, [3075] = true,
}

local WORM = 3492

-- Every general shop explains its worm sixpacks and lists them among its goods.
local function isWormOffer(line)
	return line:find("^I sell worms only in six%-?packs") ~= nil
end

local function withoutWorms(line)
	line = line:gsub(" and six%-packs of worms, too%.", ", too.") -- Ahmet
	line = line:gsub(", fishing rods and sixpacks of worms", " and fishing rods")
	line = line:gsub(", sixpacks of worms", "")
	return line
end

-- 7.72 line -> 7.4 line, or false to drop the rule.
local TALK = {
	-- Alexander
	["I'm selling runes, life rings, wands, rods and crystal balls."] =
		"I'm selling runes, life rings and crystal balls.",
	-- Asima, Sigurd, Tandros, Topsy, Xodet
	["I'm selling life and mana fluids, runes, wands, rods and spellbooks."] =
		"I'm selling life and mana fluids, runes and spellbooks.",
	-- Every magic shop; Frans in his own way.
	["I sell blank runes and spell runes."] = "I sell blank runes.",
	["I sell blank ruuuuunes and spell ruuuuunes."] = "I sell blank ruuuuunes.",
	-- Fenech
	["I sell runes, wands, rods and spellbooks."] = "I sell runes and spellbooks.",
	-- Frans
	["I am selliiiing ruuuunes, wands, roooods and spellbooooooks."] =
		"I am selliiiing ruuuunes and spellbooooooks.",
	-- Rachel
	["I am the head alchemist of Carlin. I keep the secret recipies of our ancestors. Besides, I am selling mana and life fluids, spellbooks, wands, rods and runes."] =
		"I am the head alchemist of Carlin. I keep the secret recipies of our ancestors. Besides, I am selling mana and life fluids, spellbooks and runes.",
	-- Shiriel
	["I sell mystic runes, spellbooks, wands, rods and fluids of life or mana."] =
		"I sell mystic runes, spellbooks and fluids of life or mana.",
	-- Tandros
	["I am selling items of magic power such as runes, wands, rods, life fluids and mana fluids."] =
		"I am selling items of magic power such as runes, life fluids and mana fluids.",
	-- Haroun: he still trades magic light wands.
	["I'm buying wands of vortex, wands of dragonbreath, wands of plague, wands of cosmic energy and wands of inferno as well as magic light wands."] =
		"I'm buying magic light wands.",
	["I'm not interested in rods."] = false,
	-- Yaman
	["My task is to buy and sell supplies. We are dealing with magical equipment like rings, amulets, rods and some special items."] =
		"My task is to buy and sell supplies. We are dealing with magical equipment like rings, amulets and some special items.",
	["I'm buying snakebite rods, moonlight rods, volcanic rods, quagmire rods and tempest rods."] = false,
	["I'm not interested in wands."] = false,
}

-- The rule as 7.4 has it, or nil when 7.4 has no such rule.
local function rule740(rule)
	local actions, changed = {}, false
	for i, action in ipairs(rule.actions or {}) do
		local set = action.set
		if type(set) == "table" and set.var == "type" and (WANDS[set.value] or set.value == WORM) then
			return nil
		end
		local line = action.say and TALK[action.say]
		if line == nil and type(action.say) == "string" then
			local shorter = withoutWorms(action.say)
			if shorter ~= action.say then
				line = shorter
			end
		end
		if line == false or (type(action.say) == "string" and isWormOffer(action.say)) then
			return nil
		elseif line then
			action = { say = line }
			changed = true
		end
		actions[i] = action
	end
	if not changed then
		return rule
	end
	local out = {}
	for k, v in pairs(rule) do
		out[k] = v
	end
	out.actions = actions
	return out
end

-- "The same as the rule above", which goes when that rule goes.
local function repeatsPrevious(rule)
	local actions = rule.actions or {}
	return #actions == 1 and actions[1].repeatPrevious == true
end

function NpcDialogue(spec)
	if type(spec) ~= "table" or type(spec.rules) ~= "table" then
		return NpcShops740.baseDialogue(spec)
	end
	local out = {}
	for k, v in pairs(spec) do
		out[k] = v
	end
	out.rules = {}
	local dropped = false
	for _, rule in ipairs(spec.rules) do
		if not (dropped and repeatsPrevious(rule)) then
			local new = rule740(rule)
			dropped = new == nil
			out.rules[#out.rules + 1] = new
		end
	end
	return NpcShops740.baseDialogue(out)
end
