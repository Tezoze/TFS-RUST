-- Heal Friend (8.60). TibiaWiki "Heal Friend" rev 277544 (2010-01-14): 140 mana, level 18, premium, druids.
-- Cast natively (tfs-rust-core spell/heal_friend_772.rs): target by name, same floor within 7x5. 8.1 heals
-- floor(level / 5) + magicLevel * 10 to floor(level / 5) + magicLevel * 14 (formulas.magic.healFriend in
-- data/formulas/860.lua, c = 10 and d = 14 on TibiaWiki "Formulae" rev 322095 (2010-08-22)). This file only registers the spell.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:hasPlayerNameParam(true)
spell:hasParams(true)
spell:needTarget(true)
spell:name("Heal Friend")
spell:words("ex,ura, sio")
spell:level(18)
spell:mana(140)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Druid", "Elder Druid")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
