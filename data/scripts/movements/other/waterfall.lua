-- Anything that falls into a waterfall is washed away (7.72 moveuse.dat, Misc:
-- Collision on 1718-1721 -> Delete(Obj2), Effect(Obj1,2)).
local event = MoveEvent()

function event.onAddItem(item, tileitem, position)
	item:remove()
	tileitem:getPosition():sendMagicEffect(CONST_ME_LOSEENERGY)
	return true
end

event:id(1718, 1719, 1720, 1721)
event:tileItem(true)
event:register()
