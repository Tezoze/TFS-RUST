-- Disintegrate (8.60). TibiaWiki "Disintegrate" rev 307047 (2010-07-03).
-- Made with 200 mana and 3 soul at level 21; 3 charges; used from magic level 4 and
-- level 21. The rest is the 7.72 script (data/scripts/spells/runes/desintegrate_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(200)
spell:level(21)
spell:soul(3)
spell:isAggressive(false)
spell:name("Disintegrate")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer", "Paladin", "Royal Paladin")
spell:words("ad,ito, tera")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3197, 3)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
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
rune:isAggressive(true)
rune:level(21)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
