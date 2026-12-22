-- 7.4 Heal Friend (docs/740.md): the 7.72 file with 7.4 requirements and costs.
-- 7.72 Heal Friend is cast natively (tfs-rust-core spell/heal_friend_772.rs, magic.cc HealFriend):
-- target by name, same floor within 7x5, heal ComputeDamage(120, 40). This file only registers
-- the spell's words, cost and vocations.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:mana(70)
spell:magicLevel(7)
spell:isPremium(true)
spell:isAggressive(false)
spell:hasPlayerNameParam(true)
spell:hasParams(true)
spell:needTarget(true)
spell:name("Heal Friend")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,ura, sio")
spell:cooldown(1000) -- 7.72 HealFriend: CheckMana(..., 1000) in magic.cc
spell:register()
