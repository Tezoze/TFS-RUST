-- Enchant Party (8.60). TibiaWiki "Enchant Party" rev 257721 (2009-08-07): level 32, premium, sorcerers.
-- Magic level +1 for 2 minutes on every party member on the 37 squares around the caster. Mana varies:
-- ceil(X * 0.9^(X-1) * 120) for X members (base from TFS, the page gives none).
-- Cast natively (tfs-rust-core spell/buff_840.rs); the mana below is replaced by that cost.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:isSelfTarget(true)
spell:name("Enchant Party")
spell:words("ut,ori, mas, sio")
spell:level(32)
spell:mana(0)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Sorcerer", "Master Sorcerer")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
