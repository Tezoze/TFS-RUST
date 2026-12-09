-- 7.72 teleporters whose moveuse.dat rule is not the plain "MoveTop, Effect 11 at both
-- ends" (other effects, none, effect at the destination only, players only, a quest value).
-- In the map they carry action id 3200 and no destination; the rule for each is here,
-- by the teleporter's position. `here` is the teleporter field, as `Effect(Obj1, ...)`.

local here = "here"

local function key(x, y, z)
	return x * 0x100000 + y * 0x10 + z
end

local teleporters = {
	-- moveuse.dat:1395 "Rookgaard Academy"
	[key(32082, 32171, 9)] = {dest = {x = 32090, y = 32172, z = 9}},
	-- moveuse.dat:1394 "Rookgaard Academy"
	[key(32089, 32171, 9)] = {dest = {x = 32081, y = 32172, z = 9}},
	-- moveuse.dat:1393 "Senja Castle Exit"
	[key(32107, 31566, 9)] = {dest = {x = 32189, y = 31625, z = 4}},
	-- moveuse.dat:1335
	[key(32176, 31864, 15)] = {dest = {x = 32176, y = 31870, z = 15}, effects = {{at = {x = 32176, y = 31870, z = 15}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1332
	[key(32177, 31864, 15)] = {dest = {x = 32177, y = 31870, z = 15}, effects = {{at = {x = 32177, y = 31870, z = 15}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1392 "Senja Castle Entrance"
	[key(32187, 31622, 8)] = {dest = {x = 32107, y = 31567, z = 9}},
	-- moveuse.dat:1387 "Fibula Dungeon Exit"
	[key(32208, 32433, 10)] = {dest = {x = 32167, y = 32438, z = 9}, effects = {{at = here, effect = 15}, {at = {x = 32167, y = 32438, z = 9}, effect = 15}}},
	-- moveuse.dat:1388 "Deeper Fibula Entrance"
	[key(32212, 32433, 10)] = {dest = {x = 32281, y = 32389, z = 10}, effects = {{at = here, effect = 15}, {at = {x = 32281, y = 32389, z = 10}, effect = 15}}},
	-- moveuse.dat:1389 "Deeper Fibula Exit"
	[key(32234, 32502, 10)] = {dest = {x = 32167, y = 32438, z = 9}, effects = {{at = here, effect = 15}, {at = {x = 32167, y = 32438, z = 9}, effect = 15}}},
	-- moveuse.dat:1330
	[key(32259, 31847, 15)] = {dest = {x = 32245, y = 31891, z = 14}, effects = {{at = {x = 32245, y = 31891, z = 14}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1329
	[key(32259, 31858, 15)] = {dest = {x = 32312, y = 31974, z = 13}, effects = {{at = {x = 32312, y = 31974, z = 13}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1328
	[key(32262, 31889, 10)] = {dest = {x = 32259, y = 31892, z = 10}, effects = {{at = {x = 32259, y = 31892, z = 10}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1326
	[key(32266, 31857, 12)] = {dest = {x = 32266, y = 31864, z = 12}, effects = {{at = {x = 32266, y = 31864, z = 12}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1327
	[key(32266, 31863, 12)] = {dest = {x = 32259, y = 31892, z = 10}, effects = {{at = {x = 32259, y = 31892, z = 10}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1324
	[key(32267, 31847, 15)] = {dest = {x = 32275, y = 31905, z = 13}, effects = {{at = {x = 32275, y = 31905, z = 13}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1325
	[key(32267, 31858, 15)] = {dest = {x = 32186, y = 31938, z = 14}, effects = {{at = {x = 32186, y = 31938, z = 14}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1322
	[key(32274, 31847, 15)] = {dest = {x = 32171, y = 31855, z = 15}, effects = {{at = {x = 32171, y = 31855, z = 15}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1323
	[key(32274, 31858, 15)] = {dest = {x = 32216, y = 31846, z = 15}, effects = {{at = {x = 32216, y = 31846, z = 15}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1386 "Demona Exit"
	[key(32400, 31656, 15)] = {dest = {x = 32492, y = 31697, z = 7}, effects = {{at = {x = 32492, y = 31697, z = 7}, effect = 13}}},
	-- moveuse.dat:1402
	[key(32476, 31904, 3)] = {dest = {x = 32476, y = 31904, z = 4}, effects = {{at = {x = 32476, y = 31904, z = 4}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1401
	[key(32476, 31904, 5)] = {dest = {x = 32476, y = 31904, z = 6}, effects = {{at = {x = 32476, y = 31904, z = 6}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1400
	[key(32479, 31904, 2)] = {dest = {x = 32479, y = 31904, z = 3}, effects = {{at = {x = 32479, y = 31904, z = 3}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1398
	[key(32481, 31904, 4)] = {dest = {x = 32481, y = 31904, z = 5}, effects = {{at = {x = 32481, y = 31904, z = 5}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1399
	[key(32481, 31905, 1)] = {dest = {x = 32480, y = 31905, z = 2}, effects = {{at = {x = 32480, y = 31905, z = 2}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1385 "Ancient Temple"
	[key(32526, 32155, 12)] = {dest = {x = 32554, y = 32212, z = 11}},
	-- moveuse.dat:1384 "Ancient Temple"
	[key(32554, 32213, 11)] = {dest = {x = 32526, y = 32156, z = 12}},
	-- moveuse.dat:1296
	[key(32615, 32484, 10)] = {dest = {x = 32615, y = 32483, z = 9}, effects = {{at = {x = 32615, y = 32483, z = 9}, effect = 13}}, playersOnly = true},
	-- moveuse.dat:1358 "Hellgate Entrance"
	[key(32675, 31646, 10)] = {dest = {x = 32725, y = 31589, z = 12}, effects = {{at = {x = 32725, y = 31589, z = 12}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1299 "Desert Dungeon Exit"
	[key(32676, 32100, 8)] = {dest = {x = 32660, y = 32113, z = 8}},
	-- moveuse.dat:1282 "teleport banuta back"
	[key(32749, 32538, 10)] = {dest = {x = 32840, y = 32533, z = 9}, effects = {{at = here, effect = 15}, {at = {x = 32840, y = 32533, z = 9}, effect = 15}}},
	-- moveuse.dat:1412 "The Void Exit"
	[key(32780, 32255, 11)] = {dest = {x = 32767, y = 32229, z = 7}},
	-- moveuse.dat:1411 "The Void Entrance"
	[key(32787, 32327, 7)] = {dest = {x = 32776, y = 32255, z = 11}},
	-- moveuse.dat:1355 "Black Pyramid Quest (2)"
	[key(32794, 31576, 5)] = {dest = {x = 32812, y = 31577, z = 5}, effects = {{at = {x = 32812, y = 31577, z = 5}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1354 "Black Pyramid Quest (1)"
	[key(32812, 31576, 5)] = {dest = {x = 32794, y = 31577, z = 5}, effects = {{at = {x = 32794, y = 31577, z = 5}, effect = 11}}, playersOnly = true},
	-- moveuse.dat:1406 "Isle of Mist Exit"
	[key(32859, 32338, 7)] = {dest = {x = 32836, y = 32294, z = 7}},
	-- moveuse.dat:1290 "Black Knight Room Entrance"
	[key(32874, 31941, 12)] = {dest = {x = 32874, y = 31942, z = 11}},
	-- moveuse.dat:1291 "Black Knight Room Exit"
	[key(32874, 31955, 11)] = {dest = {x = 32874, y = 31953, z = 12}},
	-- moveuse.dat:1285 "teleport banuta deepest up"
	[key(32883, 32633, 11)] = {dest = {x = 32839, y = 32532, z = 9}, effects = {{at = here, effect = 21}, {at = {x = 32839, y = 32532, z = 9}, effect = 21}}, playersOnly = true},
	-- moveuse.dat:1281 "Forbidden Land Entrance"
	[key(33027, 32580, 6)] = {dest = {x = 33021, y = 32605, z = 7}, effects = {{at = here, effect = 15}, {at = {x = 33021, y = 32605, z = 7}, effect = 15}}},
	-- moveuse.dat:1258
	[key(33052, 32779, 14)] = {dest = {x = 33133, y = 32642, z = 8}, effects = {{at = here, effect = 15}, {at = {x = 33133, y = 32642, z = 8}, effect = 15}}},
	-- moveuse.dat:1315
	[key(33070, 31620, 14)] = {dest = {x = 33070, y = 31620, z = 15}},
	-- moveuse.dat:1241
	[key(33124, 32759, 14)] = {dest = {x = 33133, y = 32642, z = 8}, effects = {{at = {x = 33124, y = 32759, z = 14}, effect = 11}, {at = {x = 33133, y = 32642, z = 8}, effect = 11}}},
	-- moveuse.dat:1234
	[key(33150, 32864, 7)] = {dest = {x = 33147, y = 32864, z = 7}, effects = {{at = here, effect = 15}, {at = {x = 33147, y = 32864, z = 7}, effect = 15}}},
	-- moveuse.dat:1228
	[key(33178, 32664, 15)] = {dest = {x = 33128, y = 32656, z = 15}, effects = {{at = here, effect = 11}, {at = {x = 33128, y = 32656, z = 15}, effect = 11}}, playersOnly = true, quest = {259, 0}},
	-- moveuse.dat:1223
	[key(33183, 32757, 15)] = {dest = {x = 33190, y = 32947, z = 15}, effects = {{at = {x = 33183, y = 32757, z = 15}, effect = 11}, {at = {x = 33191, y = 32947, z = 15}, effect = 11}}},
	-- moveuse.dat:1313
	[key(33278, 31592, 11)] = {dest = {x = 33279, y = 31592, z = 12}, effects = {{at = here, effect = 15}, {at = {x = 33279, y = 31592, z = 12}, effect = 15}}},
	-- moveuse.dat:1312
	[key(33286, 31589, 12)] = {dest = {x = 33277, y = 31592, z = 11}, effects = {{at = here, effect = 15}, {at = {x = 33277, y = 31592, z = 11}, effect = 15}}},
	-- moveuse.dat:1310
	[key(33324, 31592, 14)] = {dest = {x = 33324, y = 31592, z = 15}},
}

local function teleport(position, player)
	local rule = teleporters[key(position.x, position.y, position.z)]
	if not rule or (rule.playersOnly and not player) then
		return
	end
	doRelocate(position, rule.dest)
	for _, e in ipairs(rule.effects or {}) do
		Game.sendMagicEffect(e.at == here and position or e.at, e.effect)
	end
	if rule.quest and player then
		player:setStorageValue(rule.quest[1], rule.quest[2])
	end
end

local stepIn = MoveEvent()

function stepIn.onStepIn(creature, item, position, fromPosition)
	teleport(item:getPosition(), creature:getPlayer())
end

stepIn:aid(3200)
stepIn:register()

local addItem = MoveEvent()

function addItem.onAddItem(moveitem, tileitem, position)
	teleport(tileitem:getPosition(), nil)
end

addItem:aid(3200)
addItem:tileItem(true)
addItem:register()
