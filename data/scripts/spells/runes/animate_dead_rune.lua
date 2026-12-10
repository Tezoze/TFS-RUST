local spell = Spell(SPELL_INSTANT)

spell:mana(600)
spell:level(27)
spell:isPremium(true) -- 7.72 InitSpells Flags & 2
spell:soul(5)
spell:isAggressive(false)
spell:name("Animate Dead")
spell:vocation("Sorcerer", "Master Sorcerer")
spell:words("ad,ana, mort")

function spell.onCastSpell(creature, variant)
	return creature:conjureItem(spell, 3147, 3203, 1)
end

spell:cooldown(1000) -- 7.72 RuneSpell: CheckMana(..., 1000) in magic.cc
spell:register()

local rune = Spell(SPELL_RUNE)

function rune.onCastSpell(creature, variant)
	local position = variant:getPosition()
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
					position:sendMagicEffect(CONST_ME_MAGIC_BLUE)
					return true
				end
			end
		end
	end

	creature:getPosition():sendMagicEffect(CONST_ME_POFF)
	creature:sendCancelMessage(RETURNVALUE_NOTPOSSIBLE)
	return false
end

rune:runeMagicLevel(4)
rune:runeId(3203)
rune:charges(1)
rune:allowFarUse(true)
rune:blockWalls(true)
rune:checkFloor(true)
rune:isBlocking(true, true)
rune:isAggressive(true) -- 7.72 spell 83 Flags = 3 (magic.cc:5063)
rune:register()
