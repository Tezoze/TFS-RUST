-- 8.0 skill potions (Ice Islands, Summer Update 2007; tibia.com news 531). The 8.1 health and
-- mana potions do not exist yet; data/versions/860 replaces this file with the 8.60 potions.
-- Sources: TibiaWiki pages as they were before 8.1 (2007-12-11). Each potion is used on yourself
-- or on another player, leaves no flask and changes skills for a while. They share one condition
-- slot, so a new one replaces the old. The drink texts and sparkles of Berserk and Bullseye are
-- TFS's: the 2007 pages give none.

local SORCERER, DRUID = 1, 2

-- "Berserk Potion" rev 122775 (2007-09-25): "increases 5 points of your Melee skill (fist, sword,
-- axe and club), and decreases 10 points of your shielding skill for 10 minutes". (8.60's page
-- leaves fist out.)
local berserk = Condition(CONDITION_ATTRIBUTES)
berserk:setParameter(CONDITION_PARAM_TICKS, 10 * 60 * 1000)
berserk:setParameter(CONDITION_PARAM_SKILL_MELEE, 5)
berserk:setParameter(CONDITION_PARAM_SKILL_FIST, 5)
berserk:setParameter(CONDITION_PARAM_SKILL_SHIELD, -10)
-- "Mastermind Potion" rev 113724 (2007-07-17): magic level +3, "for a certain period of time",
-- only sorcerers and druids, "You feel smarter." The time is the 8.60 page's 10 minutes (rev
-- 293638); its "decrease your defense" has no value and is not modelled.
local mastermind = Condition(CONDITION_ATTRIBUTES)
mastermind:setParameter(CONDITION_PARAM_TICKS, 10 * 60 * 1000)
mastermind:setParameter(CONDITION_PARAM_STAT_MAGICPOINTS, 3)
-- "Bullseye Potion" rev 127946 (2007-11-15): "increases distance skill by 5 points while
-- decreasing shielding by 10 points for 30 minutes". (8.60's page says 10 minutes.)
local bullseye = Condition(CONDITION_ATTRIBUTES)
bullseye:setParameter(CONDITION_PARAM_TICKS, 30 * 60 * 1000)
bullseye:setParameter(CONDITION_PARAM_SKILL_DISTANCE, 5)
bullseye:setParameter(CONDITION_PARAM_SKILL_SHIELD, -10)

local potions = {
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
	if not potion.vocations then
		return true
	end
	local vocation = target:getVocation()
	local base = vocation and baseVocation(vocation:getId()) or 0
	for _, id in ipairs(potion.vocations) do
		if id == base then
			return true
		end
	end
	return false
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
	who:addCondition(potion.condition)
	who:getPosition():sendMagicEffect(potion.effect)
	who:say(potion.say, TALKTYPE_MONSTER_SAY)
	item:remove(1)
	return true
end

for id in pairs(potions) do
	action:id(id)
end

action:register()
