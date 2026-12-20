-- 8.0 burst arrow (replaces data/scripts/weapons/burst_arrow.lua from 8.0 on).
-- Since 8.0 arrow and bolt damage, the burst arrow's included, comes from the distance skill
-- and the ammunition's attack, not from magic level (Summer Update 2007, tibia.com news 528).
-- TibiaWiki "Burst Arrow" rev 126101 (2007-10-29): attack 28 (catalog 3449), a 3x3 area of
-- physical damage, "so even if the shot misses the target will be hit"; rev 301254 (2010-06-02)
-- says the same as of 8.60 ("You never miss your target with burst arrows"). The same 2010
-- page, and "Skull System" rev 297293, say a black-skulled player cannot use them (8.5): the
-- arrow then bursts on no one. No one has a black skull before 8.5.
local weapon = Weapon(WEAPON_AMMO)

local area = createCombatArea({
	{1, 1, 1},
	{1, 3, 1},
	{1, 1, 1}
})

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_FIREAREA)
combat:setParameter(COMBAT_PARAM_DISTANCEEFFECT, CONST_ANI_BURSTARROW)
combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
combat:setParameter(COMBAT_PARAM_BLOCKSHIELD, false)
combat:setFormula(COMBAT_FORMULA_SKILL, 0, 0, 1, 0)
combat:setArea(area)

function weapon.onUseWeapon(player, variant, hit)
	if player:getSkull() == SKULL_BLACK then
		return false
	end
	return combat:execute(player, variant)
end

weapon:action("removecount")
weapon:id(3449)
weapon:register()
