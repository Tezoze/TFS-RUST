-- 7.4 Explosion (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(180)
spell:magicLevel(12)
spell:isAggressive(false)
spell:name("Explosion")
spell:vocation("Sorcerer", "Master Sorcerer", "Druid", "Elder Druid")
spell:words("ad,evo, mas, hur")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3200, 3)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("damage", { damage = 60, variation = 40, type = COMBAT_PHYSICALDAMAGE, radius = 1, effect = CONST_ME_EXPLOSIONAREA, shoot = CONST_ANI_FIRE })

rune:runeMagicLevel(6)
rune:runeId(3200)
rune:charges(3)
rune:allowFarUse(true)
rune:isBlocking(true)
rune:register()
