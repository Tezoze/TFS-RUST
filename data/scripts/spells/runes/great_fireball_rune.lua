local spell = Spell(SPELL_INSTANT)

spell:mana(480)
spell:level(23)
spell:soul(3)
spell:isAggressive(false)
spell:name("Great Fireball")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,ori, gran, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3191, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 50, variation = 15, type = COMBAT_FIREDAMAGE, minMultiplier = true, radius = 4, effect = CONST_ME_FIREAREA, shoot = CONST_ANI_FIRE })

rune:runeMagicLevel(4)
rune:runeId(3191)
rune:charges(2)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(true)
rune:register()
