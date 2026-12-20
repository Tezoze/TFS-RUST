-- Cure Poison Rune (8.60). TibiaWiki "Cure Poison Rune" rev 307503 (2010-07-04).
-- Made with 200 mana and 1 soul at level 15; 1 charge; used from magic level 0 and
-- level 15. The rest is the 7.72 script (data/scripts/spells/runes/antidote_rune.lua).
local spell = Spell(SPELL_INSTANT)

spell:mana(200)
spell:level(15)
spell:soul(1)
spell:magicLevel(0)
spell:isAggressive(false)
spell:name("Cure Poison Rune")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,ana, pox")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3153, 1)
end

spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()

local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setParameter(COMBAT_PARAM_DISPEL, CONDITION_POISON)
combat:setParameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, true)
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

rune:runeMagicLevel(0)
rune:runeId(3153)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:isAggressive(false)
rune:needTarget(true)
rune:level(15)
rune:group(2) -- 8.1 healing and support group
rune:groupCooldown(1000)
rune:register()
