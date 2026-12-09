-- 772 Instruments (`moveuse.dat:129-152`) + Fun cornucopia TypeID 3103 (`:38-39`).
-- `Random(n)` is `math.random(1,100) <= n` (`moveuse.cc:349-350`).
-- Bongo 3951 / war drum 3953 have no 772 UseEvent; gated on extraInstruments.

local instruments = {
	[2948] = {effect = CONST_ME_SOUND_GREEN}, -- wooden flute
	[2949] = {effect = CONST_ME_SOUND_GREEN}, -- lyre
	[2950] = {effect = CONST_ME_SOUND_GREEN}, -- lute
	[2952] = {effect = CONST_ME_SOUND_GREEN}, -- drum
	[2953] = {effect = CONST_ME_SOUND_GREEN}, -- panpipes
	[2954] = {effect = CONST_ME_SOUND_GREEN}, -- simple fanfare
	[2955] = {effect = CONST_ME_SOUND_GREEN}, -- fanfare
	[2956] = {effect = CONST_ME_SOUND_GREEN}, -- royal fanfare
	[2957] = {effect = CONST_ME_SOUND_GREEN}, -- post horn
	[2958] = {effect = CONST_ME_SOUND_GREEN}, -- war horn
	[2959] = {effects = {failure = CONST_ME_SOUND_PURPLE, success = CONST_ME_SOUND_GREEN}, chance = 50}, -- piano
	[2960] = {effects = {failure = CONST_ME_SOUND_PURPLE, success = CONST_ME_SOUND_GREEN}, chance = 50}, -- piano
	[2961] = {effects = {failure = CONST_ME_SOUND_PURPLE, success = CONST_ME_SOUND_GREEN}, chance = 50}, -- piano
	[2962] = {effects = {failure = CONST_ME_SOUND_PURPLE, success = CONST_ME_SOUND_GREEN}, chance = 50}, -- piano
	[2963] = {effect = CONST_ME_SOUND_GREEN}, -- harp
	[2964] = {effect = CONST_ME_SOUND_GREEN}, -- harp
	[3219] = {effect = CONST_ME_SOUND_GREEN}, -- Waldo's post horn
	[2965] = {effects = {failure = CONST_ME_POFF, success = CONST_ME_SOUND_GREEN}, chance = 10}, -- didgeridoo TypeID 2965
	-- Fun 3103: Random(95) Effect 19 + Create×10 grapes; else Effect 19 + Create×9 + Change→grapes.
	[3103] = {effect = CONST_ME_SOUND_GREEN, itemId = 3592, itemCount = 10, failItemCount = 9, chance = 95, transformOnFail = 3592},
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
		end
	end

	item:getPosition():sendMagicEffect(instrument.effect or instrument.effects and chance and instrument.effects.success or instrument.effects.failure)

	-- `Create(Obj1, ...)` puts each item where the cornucopia is: its container, or the
	-- map field (`moveuse.cc` Create), after the effect.
	local count = instrument.itemId and (chance and instrument.itemCount or instrument.failItemCount)
	if count then
		local parent = item:getParent()
		local inContainer = parent and (parent:isContainer() or parent:isPlayer())
		for _ = 1, count do
			if inContainer then
				parent:addItem(instrument.itemId, 1)
			else
				Game.createItem(instrument.itemId, 1, item:getPosition())
			end
		end
	end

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


-- Vashresamun instruments (`moveuse.dat:412-425`): every one, anywhere, plays its own
-- effect and steps quest value 259 along the tune (drum, panpipes, lyre, lute, horn),
-- else resets it to 0. Quest values start at 0 in 7.72, TFS storage at -1.
local vashresamun = {
	[3255] = {effect = 23, from = 0, to = 1}, -- drum
	[3256] = {effect = 19}, -- simple fanfare
	[3257] = {effect = 24, from = 4, to = 5}, -- horn
	[3258] = {effect = 25, from = 2, to = 3}, -- lute
	[3259] = {effect = 19}, -- horn
	[3260] = {effect = 22, from = 3, to = 4}, -- lyre
	[3261] = {effect = 20, from = 1, to = 2}, -- panpipes
	[3262] = {effect = 19}, -- harp
}

local tune = Action()

function tune.onUse(player, item, fromPosition, target, toPosition)
	local instrument = vashresamun[item:getId()]
	item:getPosition():sendMagicEffect(instrument.effect)
	local step = math.max(player:getStorageValue(259), 0)
	player:setStorageValue(259, instrument.from == step and instrument.to or 0)
	return true
end

for id in pairs(vashresamun) do
	tune:id(id)
end

tune:register()
