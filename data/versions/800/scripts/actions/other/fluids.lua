-- 7.9 copy of data/scripts/actions/other/fluids.lua (772 UseLiquidContainer, `moveuse.cc:1692-1818`)
-- with the 7.9 slime: "Poison Damage when drinking slime has been reduced and will stop before the
-- character dies" (TibiaWiki "Updates/7.9" rev 128289, 2007-11-20; still so in rev 257208, 2009).
-- The damage is a poison field's (TibiaWiki "Slime (Liquid)" rev 113953, 2007-07-17, and rev
-- 277578, 2010-01-15: "Damage is equal to the damage from a Poison Field"): the poison field's
-- pool of 100 (items.ron 2121 `cycles: 100`) instead of 200.
-- Fill LIQUIDSOURCE → pour empty dest container → drink iff dest is self → else spill 2886.
-- Mana and life amounts are `DrinkPotion` (`magic.cc:4327`): 100±50 and 50±25 on the glibc stream.

local items = {
	2524, 2873, 2874, 2875, 2876, 2877,
	2879, 2880, 2881, 2882, 2885, 2893,
	2901, 2902, 2903, 2904, 3477, 3478,
	3479, 3480, 3465
}

local drunk = Condition(CONDITION_DRUNK)

local SLIME_POISON = 100 -- the poison field's pool (items.ron 2121 `field: Field(kind: Poison, cycles: 100)`)

local function destIsSelf(player, target, toPosition)
	if type(target.isCreature) == "function" and target:isCreature() then
		return target:getId() == player:getId()
	end
	local tile = Tile(toPosition)
	if not tile then
		return false
	end
	local creature = tile:getBottomCreature()
	return creature ~= nil and creature:getId() == player:getId()
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition, isHotkey)
	local fluidType = item:getFluidType()

	if target.itemid and target.itemid >= 100 then
		local destType = ItemType(target.itemid)
		if destType:getFluidSource() ~= FLUID_NONE and fluidType == FLUID_NONE then
			item:transform(item:getId(), destType:getFluidSource())
			return true
		end
		if fluidType ~= FLUID_NONE and target:getFluidType() == FLUID_NONE and destType:isFluidContainer() then
			target:transform(target:getId(), fluidType)
			item:transform(item:getId(), FLUID_NONE)
			return true
		end
	end

	local onSelf = destIsSelf(player, target, toPosition)
	if onSelf or isHotkey then
		if fluidType == FLUID_NONE then
			return onSelf or toPosition.x == 0xFFFF
		end
		-- 7.72 `UseLiquidContainer`: the bottle is emptied first (`Change`), then the
		-- liquid acts, then `Talk` says the sound. Mana and life fluid go through
		-- `DrinkPotion`, which heals before it empties the bottle.
		local potion = fluidType == FLUID_MANAFLUID or fluidType == FLUID_LIFEFLUID
		if not potion then
			item:transform(item:getId(), FLUID_NONE)
		end
		local sound = "Gulp."
		if fluidType == FLUID_BEER or fluidType == FLUID_WINE then
			player:addCondition(drunk)
			sound = "Aah..."
		elseif fluidType == FLUID_SLIME then
			-- 7.9: a poison field's poison, and it cannot kill.
			Game.damage(nil, player, DAMAGE_POISON_PERIODIC + DAMAGE_NONLETHAL, SLIME_POISON)
			sound = "Urgh!"
		elseif fluidType == FLUID_URINE then
			sound = "Urgh!"
		elseif fluidType == FLUID_MANAFLUID then
			player:drinkManaFluid()
			item:transform(item:getId(), FLUID_NONE)
			sound = "Aaaah..."
		elseif fluidType == FLUID_LIFEFLUID then
			player:drinkLifeFluid()
			item:transform(item:getId(), FLUID_NONE)
			sound = "Aaaah..."
		elseif fluidType == FLUID_LEMONADE then
			sound = "Mmmh."
		end
		player:say(sound, TALKTYPE_SAY)
		return true
	end

	if fluidType == FLUID_NONE then
		return false
	end

	local spillPos = toPosition
	if spillPos.x == 0xFFFF then
		spillPos = player:getPosition()
	end
	-- `Change(Obj, CONTAINERLIQUIDTYPE, 0)` before `CreatePool`.
	item:transform(item:getId(), FLUID_NONE)
	local splash = Game.createItem(2886, fluidType, spillPos)
	if splash then
		splash:decay()
	end
	return true
end

for _, id in ipairs(items) do
	action:id(id)
end

action:register()
