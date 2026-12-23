-- 7.4 Chameleon (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local spell = Spell(SPELL_INSTANT)

spell:mana(150)
spell:magicLevel(11)
spell:isAggressive(false)
spell:name("Chameleon")
spell:vocation("Druid", "Elder Druid")
spell:words("ad,evo, ina")
spell:reagent(3147) -- a blank rune in a hand, before any mana is spent

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3178, 1)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

-- The rules and their numbers: docs/SPELLS.md.
rune:rule("chameleon", { seconds = 200 })

rune:runeMagicLevel(4)
rune:runeId(3178)
rune:charges(1)
rune:allowFarUse(true)
rune:isSelfTarget(true)
rune:isBlocking(true)
rune:isAggressive(false)
rune:register()
