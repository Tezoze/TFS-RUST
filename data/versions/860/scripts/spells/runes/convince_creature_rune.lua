-- Convince Creature (8.60). TibiaWiki "Convince Creature" rev 307061 (2010-07-03).
-- Made with 200 mana and 3 soul at level 16; 1 charge; used from magic level 5 and
-- level 16. The rest is the 7.72 script (data/scripts/spells/runes/convince_creature_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(200)
spell:level(16)
spell:soul(3)
spell:isAggressive(false)
spell:name("Convince Creature")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,eta, sio")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3177, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local target = Creature(variant:getNumber())
	if not target or not target:isMonster() then
		creature:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
		creature:getPosition():sendMagicEffect(CONST_ME_POFF)
		return false
	end

	local monsterType = target:getType()
	if not creature:hasFlag(PlayerFlag_CanConvinceAll) then
		if not monsterType:isConvinceable() then
			creature:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
			creature:getPosition():sendMagicEffect(CONST_ME_POFF)
			return false
		end

		if #creature:getSummons() >= 2 then
			creature:sendCancelMessage("You cannot control more creatures.")
			creature:getPosition():sendMagicEffect(CONST_ME_POFF)
			return false
		end
	end

	local manaCost = target:getType():getManaCost()
	if creature:getMana() < manaCost and not creature:hasFlag(PlayerFlag_HasInfiniteMana) then
		creature:sendCancelMessage(RETURNVALUE_NOTENOUGHMANA)
		creature:getPosition():sendMagicEffect(CONST_ME_POFF)
		return false
	end

	creature:addMana(-manaCost)
	creature:addManaSpent(manaCost)
	creature:addSummon(target)
	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_BLUE)
	target:getPosition():sendMagicEffect(CONST_ME_HITAREA)
	return true
end

rune:runeMagicLevel(5)
rune:runeId(3177)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:level(16)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
