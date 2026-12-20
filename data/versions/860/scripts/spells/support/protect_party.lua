-- Protect Party (8.60). TibiaWiki "Protect Party" rev 257717 (2009-08-07): level 32, premium, paladins.
-- Shielding +3 for 2 minutes on every party member on the 37 squares around the caster. Mana varies:
-- ceil(X * 0.9^(X-1) * 90) for X members (base from TFS, the page gives none).
-- Cast natively (tfs-rust-core spell/buff_840.rs); the mana below is replaced by that cost.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:isSelfTarget(true)
spell:name("Protect Party")
spell:words("ut,amo, mas, sio")
spell:level(32)
spell:mana(0)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
