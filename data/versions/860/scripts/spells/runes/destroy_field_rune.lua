-- Destroy Field (8.60). TibiaWiki "Destroy Field" rev 307062 (2010-07-03).
-- Made with 120 mana and 2 soul at level 17; 3 charges; used from magic level 3 and
-- level 17. The rest is the 7.72 script (data/scripts/spells/runes/destroy_field_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(120)
spell:level(17)
spell:soul(2)
spell:isAggressive(false)
spell:name("Destroy Field")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer", "Paladin", "Royal Paladin")
spell:words("ad,ito, grav")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3148, 3)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local position = variant:getPosition()
	local tile = Tile(position)
	local field = tile and tile:getItemByType(ITEM_TYPE_MAGICFIELD)
	if field and table.contains(Fields, field:getId()) then
		field:remove()
		position:sendMagicEffect(CONST_ME_POFF)
		return true
	end

	creature:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
	creature:getPosition():sendMagicEffect(CONST_ME_POFF)
	return false
end

rune:runeMagicLevel(3)
rune:runeId(3148)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(false) -- 7.72 spell 30 Flags = 0 (magic.cc:4710)
rune:level(17)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
