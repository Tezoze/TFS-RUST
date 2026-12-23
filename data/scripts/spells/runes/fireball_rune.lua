local spell = Spell(SPELL_INSTANT)

spell:mana(160)
spell:level(17)
spell:soul(2)
spell:isAggressive(false)
spell:name("Fireball")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:words("ad,ori, flam")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3189, 2)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 20, variation = 5, type = COMBAT_FIREDAMAGE, minMultiplier = true, radius = 3, effect = CONST_ME_FIREAREA, shoot = CONST_ANI_FIRE })

rune:runeMagicLevel(2)
rune:runeId(3189)
rune:charges(2)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true)
rune:isAggressive(true)
rune:register()
