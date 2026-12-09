-- The 7.72 instruments are moveuse.dat rules (data/scripts/moveuse/, "Instruments" and
-- "Fun"). This script only adds the bongo and war drum, which have no 7.72 UseEvent,
-- when formulas.otherActions.extraInstruments is on.

local instruments = {
}

if formulas and formulas.otherActions and formulas.otherActions.extraInstruments then
	instruments[2951] = {effect = CONST_ME_SOUND_BLUE} -- bongo drum
	instruments[2966] = {effect = CONST_ME_SOUND_RED} -- war drum
end

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	local instrument, chance = instruments[item:getId()]
	if instrument.chance then
		chance = instrument.chance >= math.random(1, 100)

		if instrument.monster and chance then
			local monster = Game.createMonster(instrument.monster, player:getPosition(), true)
			if monster then
				player:addSummon(monster)
			end
		elseif instrument.itemId then
			local count = chance and instrument.itemCount or instrument.failItemCount
			if count then
				player:addItem(instrument.itemId, count)
			end
		end
	end

	item:getPosition():sendMagicEffect(instrument.effect or instrument.effects and chance and instrument.effects.success or instrument.effects.failure)

	if instrument.transformId then
		player:say(instrument.text, TALKTYPE_MONSTER_SAY, false, nil, item:getPosition())
		item:transform(instrument.transformId)
		item:decay(instrument.decayId)
	end

	if not chance and instrument.transformOnFail then
		item:transform(instrument.transformOnFail)
	end
	return true
end

for id in pairs(instruments) do
	action:id(id)
end

action:register()
