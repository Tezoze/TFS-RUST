-- Chameleon (8.60). TibiaWiki "Chameleon" rev 307060 (2010-07-03).
-- Made with 600 mana and 2 soul at level 27; 1 charge; used from magic level 4 and
-- level 27. The rest is the 7.72 script (data/scripts/spells/runes/chameleon_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(2)
spell:isAggressive(false)
spell:name("Chameleon")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, ina")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3178, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local condition = Condition(CONDITION_OUTFIT)
condition:setTicks(200000)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local position, item = variant:getPosition()
	if position.x == CONTAINER_POSITION then
		local container = creature:getContainerById(position.y - 64)
		if container then
			item = container:getItem(position.z)
		else
			item = creature:getSlotItem(position.y)
		end
	else
		item = Tile(position):getTopDownItem()
	end

	if not item or item.itemid == 0 or not item:getType():isMovable() then
		creature:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
		creature:getPosition():sendMagicEffect(CONST_ME_POFF)
		return false
	end

	condition:setOutfit({lookTypeEx = item.itemid})
	creature:addCondition(condition)
	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_RED)
	return true
end

rune:runeMagicLevel(4)
rune:runeId(3178)
rune:charges(1)
rune:allowFarUse(true)
rune:isSelfTarget(true)
rune:isBlocking(true)
rune:isAggressive(false)
rune:level(27)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
