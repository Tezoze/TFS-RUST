-- 7.4 Undead Legion (docs/740.md): the 7.72 file with 7.4 requirements and costs.
local combat = Combat()
combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_MAGIC_BLUE)
combat:setArea(createCombatArea(AREA_CIRCLE3X3))
combat:setParameter(COMBAT_PARAM_AGGRESSIVE, false)

local spell = Spell(SPELL_INSTANT)

-- Casts run natively (core spell/support_772.rs, 7.72 MassRaiseDead arm 85); this
-- body only runs when the native arm is missing.
function spell.onCastSpell(creature, variant)
	local positions = combat:getPositions(creature, Variant(creature:getPosition()))
    for i = 1, #positions do
		local position =  positions[i]
		local tile = Tile(position)
		if tile then
			local corpse = tile:getTopDownItem()
			if corpse then
				local itemType = corpse:getType()
				if itemType:isCorpse() and itemType:isMovable() and corpse:getActionId() == 0 then
					local monster = Game.createMonster("Skeleton", position)
					if monster then
						corpse:remove()
						creature:addSummon(monster)
					end
				end
			end
		end
    end
	return combat:execute(creature, variant)
end

spell:needLearn(true)
spell:mana(500)
spell:magicLevel(15)
spell:isPremium(true)
spell:isAggressive(true) -- 7.72 InitSpells Flags & 1
spell:name("Undead Legion")
spell:vocation("Druid", "Elder Druid")
spell:words("ex,ana, mas, mort")
spell:register()
