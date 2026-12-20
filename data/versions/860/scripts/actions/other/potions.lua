-- 8.60 potions (added in 8.1, small health and antidote in 8.2, great spirit and ultimate health in 8.11),
-- and the 8.0 skill potions.
-- Sources: TibiaWiki pages as they were before 2010-08-23 ("Potions" rev 315493, 2010-07-31, and each potion
-- page below). Used on yourself or on another player, never on a creature. The restriction is the
-- potion's flavour text, checked on the player who drinks it and said by them. A drink says "Aaaah..."
-- and leaves an empty flask (small, medium or large by potion) in the user's inventory, stacked with
-- the user's other flasks. Health potions do not cure paralysis (8.4). Potions and runes share the
-- one-second use exhaustion (TibiaWiki "Exhaust" rev 200405, 2008-11-30); the engine applies it to every
-- use-with.

local SMALL_FLASK = 20285 -- empty potion flask, 1.50 oz ("Small Empty Potion Flask" rev 314351)
local MEDIUM_FLASK = 20283 -- empty potion flask, 1.60 oz ("Medium Empty Potion Flask" rev 314352)
local LARGE_FLASK = 20284 -- empty potion flask, 1.80 oz ("Large Empty Potion Flask" rev 314353)

local SORCERER, DRUID, PALADIN, KNIGHT = 1, 2, 3, 4

-- 8.0 skill potions (Ice Islands): timed skill changes for 10 minutes. They share one slot with the
-- 8.4 party buffs, so a new one replaces the old. The 2010 pages give no vocation for Berserk and
-- Bullseye and no drink text for either; the texts are TFS's.
-- "Berserk Potion" rev 293639 (2010-04-19): sword, axe and club +5 (not fist), shielding -10.
local berserk = Condition(CONDITION_ATTRIBUTES)
berserk:setParameter(CONDITION_PARAM_TICKS, 10 * 60 * 1000)
berserk:setParameter(CONDITION_PARAM_SKILL_MELEE, 5)
berserk:setParameter(CONDITION_PARAM_SKILL_SHIELD, -10)
-- "Mastermind Potion" rev 293638 (2010-04-19): magic level +3; sorcerers and druids; "You feel smarter."
-- (its "decreases magic defense" has no value on the page and is not modelled).
local mastermind = Condition(CONDITION_ATTRIBUTES)
mastermind:setParameter(CONDITION_PARAM_TICKS, 10 * 60 * 1000)
mastermind:setParameter(CONDITION_PARAM_STAT_MAGICPOINTS, 3)
-- "Bullseye Potion" rev 293637 (2010-04-19): distance +5, shielding -10.
local bullseye = Condition(CONDITION_ATTRIBUTES)
bullseye:setParameter(CONDITION_PARAM_TICKS, 10 * 60 * 1000)
bullseye:setParameter(CONDITION_PARAM_SKILL_DISTANCE, 5)
bullseye:setParameter(CONDITION_PARAM_SKILL_SHIELD, -10)

-- health / mana are {min, max}. Ranges the 2010 pages only give as an average use today's wiki
-- range with the same average (docs/860/SPELLS_POTIONS_860.md).
local potions = {
	-- "Small Health Potion" rev 233902 (2009-04-03): 60 to 85.
	[7876] = { health = { 60, 85 }, flask = SMALL_FLASK },
	-- "Health Potion" rev 314325 (2010-07-27): about 150.
	[20266] = { health = { 125, 175 }, flask = SMALL_FLASK },
	-- "Mana Potion" rev 314322 (2010-07-27): 75 to 125.
	[20268] = { mana = { 75, 125 }, flask = SMALL_FLASK },
	-- "Strong Health Potion" rev 319017 (2010-08-07): about 300; knights and paladins of level 50.
	[20236] = {
		health = { 250, 350 }, flask = MEDIUM_FLASK, level = 50, vocations = { KNIGHT, PALADIN },
		text = "This potion can only be consumed by knights and paladins of level 50 or higher.",
	},
	-- "Strong Mana Potion" rev 314323 (2010-07-27): 115 to 185; sorcerers, druids and paladins of level 50.
	[20237] = {
		mana = { 115, 185 }, flask = MEDIUM_FLASK, level = 50, vocations = { SORCERER, DRUID, PALADIN },
		text = "This potion can only be consumed by sorcerers, druids and paladins of level 50 or higher.",
	},
	-- "Great Health Potion" rev 322205 (2010-08-22): 8.11 cut the average from 600 to 500; knights of level 80.
	[20239] = {
		health = { 425, 575 }, flask = LARGE_FLASK, level = 80, vocations = { KNIGHT },
		text = "This potion can only be consumed by knights of level 80 or higher.",
	},
	-- "Great Mana Potion" rev 321425 (2010-08-18): about 150 to 250; sorcerers and druids of level 80.
	[20238] = {
		mana = { 150, 250 }, flask = LARGE_FLASK, level = 80, vocations = { SORCERER, DRUID },
		text = "This potion can only be consumed by sorcerers and druids of level 80 or higher.",
	},
	-- "Great Spirit Potion" rev 314329 (2010-07-27): around 300 hit points and 150 mana; paladins of level 80.
	[7642] = {
		health = { 250, 350 }, mana = { 125, 185 }, flask = LARGE_FLASK, level = 80, vocations = { PALADIN },
		text = "This potion can only be consumed by paladins of level 80 or higher.",
	},
	-- "Ultimate Health Potion" rev 322204 (2010-08-22): about 750; knights of level 130.
	[7643] = {
		health = { 650, 850 }, flask = LARGE_FLASK, level = 130, vocations = { KNIGHT },
		text = "This potion can only be consumed by knights of level 130 or higher.",
	},
	-- "Antidote Potion" rev 198751 (2008-11-22): cures poison.
	[7644] = { antidote = true, flask = SMALL_FLASK },
	-- The skill potions leave no flask.
	[7439] = { condition = berserk, effect = CONST_ME_MAGIC_RED, say = "You feel stronger." },
	[7440] = {
		condition = mastermind, effect = CONST_ME_MAGIC_BLUE, say = "You feel smarter.",
		vocations = { SORCERER, DRUID }, text = "Only sorcerers and druids may drink this potion.",
	},
	[7443] = { condition = bullseye, effect = CONST_ME_MAGIC_GREEN, say = "You feel more accurate." },
}

-- The base vocation (1 to 4) of a vocation id; promoted vocations are 5 to 8.
local function baseVocation(id)
	if id > 4 then
		return id - 4
	end
	return id
end

-- The player the potion is used on: the user for a hotkey use, else the player clicked on.
local function drinker(player, target, toPosition, isHotkey)
	if isHotkey then
		return player
	end
	if type(target) == "userdata" and type(target.isPlayer) == "function" and target:isPlayer() then
		return target
	end
	if toPosition.x == 0xFFFF then
		return nil
	end
	local tile = Tile(toPosition)
	if not tile then
		return nil
	end
	local creature = tile:getTopCreature()
	if creature and creature:isPlayer() then
		return creature
	end
	return nil
end

local function allowed(potion, target)
	if potion.level and target:getLevel() < potion.level then
		return false
	end
	if potion.vocations then
		local vocation = target:getVocation()
		local base = vocation and baseVocation(vocation:getId()) or 0
		for _, id in ipairs(potion.vocations) do
			if id == base then
				return true
			end
		end
		return false
	end
	return true
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local potion = potions[item:getId()]
	if not potion then
		return false
	end
	local who = drinker(player, target, toPosition, isHotkey)
	if not who then
		return false
	end
	if not allowed(potion, who) then
		who:say(potion.text, TALKTYPE_MONSTER_SAY)
		return true
	end

	if potion.antidote then
		who:removeCondition(CONDITION_POISON)
	end
	if potion.health then
		who:addHealth(math.random(potion.health[1], potion.health[2]))
	end
	if potion.mana then
		who:addMana(math.random(potion.mana[1], potion.mana[2]))
	end
	if potion.condition then
		who:addCondition(potion.condition)
	end
	who:getPosition():sendMagicEffect(potion.effect or CONST_ME_MAGIC_BLUE)
	who:say(potion.say or "Aaaah...", TALKTYPE_MONSTER_SAY)

	item:remove(1)
	if potion.flask then
		player:addItem(potion.flask, 1, true)
	end
	return true
end

for id in pairs(potions) do
	action:id(id)
end

action:register()
