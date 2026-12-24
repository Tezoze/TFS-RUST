-- 7.4 Heavy Magic Missile (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(70)
spell:magicLevel(3)
spell:isAggressive(false)
spell:name("Heavy Magic Missile")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid", "Paladin", "Royal Paladin")
spell:words("ad,ori, gran")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3198, 5)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 30, variation = 10, type = COMBAT_ENERGYDAMAGE, minMultiplier = true, effect = CONST_ME_EXPLOSIONHIT, shoot = CONST_ANI_FIRE })

rune:runeMagicLevel(1)
rune:runeId(3198)
rune:charges(5)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:register()
