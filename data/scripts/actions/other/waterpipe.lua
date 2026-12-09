-- The 7.72 water pipe (2974) is a moveuse.dat rule (data/scripts/moveuse/, "Fun").
-- This script only adds the TFS pipe 2980, which has no 7.72 UseEvent, when
-- formulas.otherActions.extraInstruments is on. Same puff as 2974: Random(90) on the
-- item, else on the player.

if formulas and formulas.otherActions and formulas.otherActions.extraInstruments then
	local action = Action()

	function action.onUse(player, item, fromPosition, target, toPosition)
		if math.random(1, 100) <= 90 then
			item:getPosition():sendMagicEffect(CONST_ME_POFF)
		else
			player:getPosition():sendMagicEffect(CONST_ME_POFF)
		end
		return true
	end

	action:id(2980)
	action:register()
end
