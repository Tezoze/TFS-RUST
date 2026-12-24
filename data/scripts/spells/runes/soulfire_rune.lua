local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:soul(3)
spell:isPremium(true)
spell:isAggressive(false)
spell:name("Soulfire")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,evo, res, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3195, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 120, variation = 20, type = COMBAT_FIREDAMAGE, overTime = true, effect = CONST_ME_HITBYFIRE, shoot = CONST_ANI_FIRE })

rune:runeMagicLevel(7)
rune:runeId(3195)
rune:charges(2)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:register()
