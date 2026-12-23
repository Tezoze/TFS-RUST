-- The foods 8.1 to 8.60 added, laid over `data/versions/800/defs/foods.lua` and
-- `data/defs/foods.lua`. Each point is 12 seconds. `[id] = false` takes a food of those files away.
-- Values: "regenseconds" of TibiaWiki in its last revisions before 2010-08-23 (8.61). The food list
-- of the TFS 8.60 pack has the same ones.
-- Not here, because they do something else: Jean Pierre's dishes (9079-9088, 11584, 11586-11588),
-- the headache pill and the party cake with its candle. Garlic bread and garlic cookies are not
-- here because players refuse to eat them.

return {
	[3250] = 5, -- carrot, 8 in 7.72
	[3595] = 5, -- carrot
	[8010] = 10, -- potato
	[8011] = 5, -- plum
	[8012] = 1, -- raspberry
	[8013] = 1, -- lemon
	[8014] = 7, -- cucumber
	[8015] = 5, -- onion
	[8016] = 1, -- jalapeno pepper
	[8017] = 5, -- beetroot
	[8019] = 11, -- chocolate cake
	[8177] = 7, -- yummy gummy worm (TibiaWiki: 88 seconds)
	[8197] = 5, -- bulb of garlic
	[10219] = 10, -- crocodile steak
	[10329] = 15, -- rice ball
	[10453] = 3, -- terramite eggs
	[11459] = 20, -- pineapple
	[11460] = 10, -- aubergine
	[11461] = 8, -- broccoli
	[11462] = 9, -- cauliflower
	[11681] = 55, -- ectoplasmic sushi
	[11682] = 18, -- dragonfruit
	[11683] = 2, -- peas
	[20229] = 2, -- ice cream cone, crispy chocolate chips
	[20836] = 4, -- walnut
	[20841] = 4, -- peanut
	[20901] = 60, -- marlin
}
