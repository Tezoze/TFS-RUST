-- The foods 7.8 to 8.0 added, laid over `data/defs/foods.lua`; 8.60 has them too. Each point is 12
-- seconds. `[id] = false` takes a food of the file below away.
-- Values: "regenseconds" of TibiaWiki in its last revisions before 2010-08-23 (8.61). The food list
-- of the TFS 8.60 pack has the same ones, except rainbow trout (15) and green perch (13).
-- It has no row for ice cream cone 7372, and the old TibiaWiki no number for 7376, which is from TFS.

return {
	[5096] = 4, -- mango
	[5678] = 8, -- tortoise egg
	[6125] = 8, -- tortoise egg from Nargor
	[6277] = 10, -- cake
	[6278] = 15, -- decorated cake
	[6392] = 12, -- valentine's cake
	[6393] = 15, -- cream cake
	[6500] = 20, -- gingerbreadman
	[6541] = 6, -- coloured egg, yellow
	[6542] = 6, -- coloured egg, red
	[6543] = 6, -- coloured egg, blue
	[6544] = 6, -- coloured egg, green
	[6545] = 6, -- coloured egg, purple
	[6569] = 1, -- candy
	[6574] = 5, -- bar of chocolate
	[7158] = 25, -- rainbow trout
	[7159] = 15, -- green perch
	[7372] = 2, -- ice cream cone, venorean dream
	[7373] = 2, -- ice cream cone, velvet vanilla
	[7374] = 2, -- ice cream cone, sweet strawberry
	[7375] = 2, -- ice cream cone, chilly cherry
	[7376] = 2, -- ice cream cone, mellow melon
	[7377] = 2, -- ice cream cone, blue-barian
}
