local moveevent = MoveEvent()

-- moveuse.dat:1030: any creature stepping here is poisoned with strength 1000
-- (Damage(Obj1, Obj2, DAMAGE_POISON_PERIODIC, 1000)); a player also gets quest value 270.
function moveevent.onStepIn(creature, item, position, fromPosition)
	Game.damage(nil, creature, DAMAGE_POISON_PERIODIC, 1000)
	if creature:isPlayer() then
		creature:getPlayer():setStorageValue(270, 1)
	end
	Game.sendMagicEffect({x = 33362, y = 32811, z = 14}, 9)
end

moveevent:aid(3015)
moveevent:register()
