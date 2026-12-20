-- Heal Party (8.60). TibiaWiki "Heal Party" rev 317222 (2010-08-03): level 32, premium, druids.
-- 20 hit points every 2 seconds for 2 minutes on every party member on the 37 squares around the caster.
-- Mana: ceil(X * 0.9^(X-1) * 120) for X members, the page's formula and table.
-- Cast natively (tfs-rust-core spell/buff_840.rs); the mana below is replaced by that cost.
local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return false
end

spell:isSelfTarget(true)
spell:name("Heal Party")
spell:words("ut,ura, mas, sio")
spell:level(32)
spell:mana(0)
spell:isPremium(true)
spell:isAggressive(false)
spell:vocation("Druid", "Elder Druid")
spell:group(2) -- 8.1 healing and support group
spell:groupCooldown(1000)
spell:register()
