local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and creature:getPlayer():getStorageValue(293) == 7 then 
		creature:getPlayer():setStorageValue(296, 1)
		item:getPosition():sendMagicEffect(13)
		-- moveuse.dat:1029 Text(Obj2, ..., 0): anonymous text at the player.
		Game.sendTextEffect(creature:getPosition(), "!-! -O- I_I (/( --I Morgathla", 0)
	end
end

moveevent:aid(3014)
moveevent:register()