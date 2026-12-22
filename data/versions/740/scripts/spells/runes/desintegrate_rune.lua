-- 7.4 Desintegrate (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(8)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:isAggressive(false)
spell:name("Desintegrate")
spell:vocation("Druid", "Elder Druid", "Paladin", "Royal Paladin", "Sorcerer", "Master Sorcerer")
spell:words("ad,ito, tera")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3197, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local position = variant:getPosition()
	local tile = Tile(position)
	if tile then
		local items = tile:getItems()
		if items then
			for i, item in ipairs(items) do
				if item:getType():isMovable() and item:getUniqueId() > 65535 and item:getActionId() == 0 and not table.contains(corpseIds, item:getId()) then
					item:remove()
				end

				if i == 500 then
					break
				end
			end
		end
	end

	position:sendMagicEffect(CONST_ME_POFF)
	return true
end

rune:runeMagicLevel(4)
rune:runeId(3197)
rune:charges(3)
-- 7.72 runes are all DistUse (objects.srv 3197); CleanupField itself throws OUTOFRANGE
-- beyond one field (magic.cc:1347), natively in rune_support_772.rs.
rune:allowFarUse(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:cooldownSpellTime(false)
rune:isAggressive(true)
rune:register()
