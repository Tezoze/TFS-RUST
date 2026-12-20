-- 8.60 burst arrow (replaces data/scripts/weapons/burst_arrow.lua for 8.60).
-- Since 8.0 arrow and bolt damage, the burst arrow's included, comes from the distance skill
-- and the ammunition's attack, not from magic level (Summer Update 2007). TibiaWiki "Burst
-- Arrow" revision 301254 (2010-06-02), as of 8.60: attack 28, "You never miss your target
-- with burst arrows", a 9 square area of physical damage that uses distance skill. The same
-- page, and "Skull System" rev 297293, say a black-skulled player cannot use them (8.5): the
-- arrow then bursts on no one.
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
