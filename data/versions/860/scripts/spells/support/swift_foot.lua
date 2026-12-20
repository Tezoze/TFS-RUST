-- Swift Foot (8.60). TibiaWiki "Swift Foot" rev 277916 (2010-01-19): 400 mana, level 55, premium, paladins.
-- Speed +80% for 10 seconds; no attacks and no attack spells meanwhile. Cannot be active together with
-- Sharpshooter. Cast natively (tfs-rust-core spell/buff_840.rs).
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:isSelfTarget(true)
spell:name("Swift Foot")
spell:words("ut,amo, tempo, san")
spell:level(55)
spell:mana(400)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Paladin", "Royal Paladin")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
