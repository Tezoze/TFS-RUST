-- 7.4 Envenom (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(100)
spell:magicLevel(7)
spell:isAggressive(false)
spell:isPremium(true)
spell:name("Envenom")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, res, pox")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3179, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 70, variation = 20, type = COMBAT_EARTHDAMAGE, overTime = true, effect = CONST_ME_HITBYPOISON, shoot = CONST_ANI_ENERGY })

rune:runeMagicLevel(4)
rune:runeId(3179)
rune:charges(3)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:needTarget(true)
rune:register()
