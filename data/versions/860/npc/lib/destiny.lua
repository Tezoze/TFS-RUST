-- 8.2 Island of Destiny and the 8.53 Rookgaard exit, for the 8.60 Oracle
-- (data/versions/860/npc/scripts/the_oracle.lua); see docs/860/HOUSES_MARRIAGE_DESTINY_860.md.
--
-- TibiaWiki "The Oracle" rev 317810 (2010-08-05): "When you are ready, The Oracle will
-- teleport you to the Island of Destiny. The Oracle only teleport players who are level 8 or
-- 9." "Island of Destiny" rev 299261: players who reached level 8 ask the Oracle to visit
-- the island, where they choose their vocation.
--
-- The 7.72 map has no Island of Destiny. A map that has it names a town "Island of
-- Destiny": the Oracle then sends players to its temple and makes it their home town.
-- Without that town she keeps the 7.72 choice of town and vocation.

NpcDestiny = {}

NpcDestiny.TOWN = "Island of Destiny"

function NpcDestiny.town()
	return Town(NpcDestiny.TOWN)
end

NpcSharedPredicate("island_of_destiny", function(npc, player)
	return NpcDestiny.town() ~= nil
end)

NpcSharedAction("oracle_to_destiny", function(npc, player, vars)
	local town = NpcDestiny.town()
	if not town then
		return
	end
	local temple = town:getTemplePosition()
	player:setTown(town)
	player:getPosition():sendMagicEffect(11)
	player:teleportTo(temple)
	temple:sendMagicEffect(11)
	vars.topic = 0
end)
