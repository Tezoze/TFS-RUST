-- 7.4 Convince Creature (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(10)
spell:isAggressive(false)
spell:name("Convince Creature")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,eta, sio")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3177, 1)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("convince", { maxSummons = 2 })

rune:runeMagicLevel(5)
rune:runeId(3177)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:register()
