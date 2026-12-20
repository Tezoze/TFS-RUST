-- Paralyse (8.60). TibiaWiki "Paralyse" rev 313834 (2010-07-25).
-- Made with 1400 mana and 3 soul at level 54; 1 charge; used from magic level 18 and
-- level 54. The rest is the 7.72 script (data/scripts/spells/runes/paralyze_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(1400)
spell:level(54)
spell:soul(3)
spell:isAggressive(false)
spell:name("Paralyse")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ana, ani")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3165, 1)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_RED)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

local condition = Condition(CONDITION_PARALYZE)
condition:setParameter(CONDITION_PARAM_TICKS, 10000)
condition:setParameter(CONDITION_PARAM_SPEED, -101)
combat:addCondition(condition)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	if creature:getVocation():getId() ~= 2 and creature:getVocation():getId() ~= 6 then
		creature:sendTextMessage(MESSAGE_STATUS_DEFAULT, Game.getReturnMessage(RETURNVALUE_YOURVOCATIONCANNOTUSETHISSPELL))
		return false
	end

	if not combat:execute(creature, variant) then
		return false
	end

	creature:getPosition():sendMagicEffect(CONST_ME_MAGIC_GREEN)
	return true
end

rune:runeMagicLevel(18)
rune:runeId(3165)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:mana(spell:mana())
rune:vocation("Druid", "Elder Druid")
rune:level(54)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
