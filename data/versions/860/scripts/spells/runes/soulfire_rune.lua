-- Soulfire (8.60). TibiaWiki "Soulfire" rev 307055 (2010-07-03).
-- Made with 420 mana and 3 soul at level 27; 3 charges; used from magic level 7 and
-- level 27. The rest is the 7.72 script (data/scripts/spells/runes/soulfire_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(420)
spell:level(27)
spell:soul(3)
spell:isAggressive(false)
spell:name("Soulfire")
spell:vocation("Druid", "Elder Druid", "Sorcerer", "Master Sorcerer")
spell:words("ad,evo, res, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3195, 3)
end

spell:isPremium(true)
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_FIREDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITBYFIRE)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_FIRE)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
combat:setParameter(COMBAT_PARAM_NODAMAGE, true)

local condition = Condition(CONDITION_FIRE)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local cycles = -creature:computeDamage(120, 20)
	condition:setParameter(CONDITION_PARAM_CYCLE, cycles / 10)
	condition:setParameter(CONDITION_PARAM_COUNT, 8)
	condition:setParameter(CONDITION_PARAM_MAX_COUNT, 8)
	condition:setParameter(CONDITION_PARAM_OWNERGUID, creature:getGuid())
	local target = Creature(variant.number)
	if target then
		target:addCondition(condition)
	end
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(7)
rune:runeId(3195)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:level(27)
rune:group(1) -- 8.1 attack group
rune:groupCooldown(2000)
rune:register()
