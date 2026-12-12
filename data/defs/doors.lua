-- Door and key item ids. Loaded at startup by `doors.rs`.
-- Pack surface: former `data/global.lua` arrays + `scripts/actions/other/doors.lua`.
-- Add later-era ids as extra rows.

return {
	schema = 1,
	keys = {
		2967, 2968, 2969, 2970, 2971, 2972, 2973,
	},
	open = {
		1630, 1633, 1652, 1655, 1670, 1673, 1693, 1684,
	},
	closed = {
		1629, 1632, 1651, 1654, 1669, 1672, 1682, 1691,
	},
	-- 7.72 objects.srv: locked doors have UseEvent ("It is locked") and only a key opens them.
	locked = {
		1628, 1631, 1650, 1653, 1668, 1671, 1683, 1692, 5006, 5007,
	},
	-- Doors without a key hole (no KeyDoor flag), and other ChangeUse objects that close
	-- into Unpass (2337 passthrough): UseChangeObject clears the field first.
	openExtra = {
		2178, 2180, 4911, 4914, 2335, 2337,
	},
	closedExtra = {
		2177, 2179, 4912, 4913, 2336,
	},
	-- 7.72 objects.srv NameDoor types and their NamedoorTarget. Opening needs house
	-- ownership, the OPEN_NAMEDOORS right or a name on the door text (UseNameDoor).
	nameDoor = {
		[1638] = 1639, [1639] = 1638, [1640] = 1641, [1641] = 1640,
		[1656] = 1657, [1657] = 1656, [1658] = 1659, [1659] = 1658,
		[1685] = 1686, [1686] = 1685, [1694] = 1695, [1695] = 1694,
		[2338] = 2339, [2339] = 2338, [2340] = 2341, [2341] = 2340,
		[5082] = 1639, [5083] = 1638, [5084] = 1641, [5085] = 1640,
	},
	openQuest = {
		1643, 1645, 1661, 1663, 1675, 1677, 1690, 1699,
	},
	closedQuest = {
		1642, 1644, 1660, 1662, 1674, 1676, 1689, 1698,
	},
	openLevel = {
		1647, 1649, 1665, 1667, 1679, 1681, 1688, 1697,
	},
	closedLevel = {
		1646, 1648, 1664, 1666, 1678, 1680, 1687, 1696,
	},
	-- Doors whose 7.72 ChangeTarget (opening/closing by hand) is not the next/previous id.
	changeTarget = {
		[1682] = 1684, [1684] = 1682,
		[1691] = 1693, [1693] = 1691,
		[4911] = 4912, [4912] = 4911,
	},
	-- Doors whose 7.72 KeydoorTarget (using a key) is not the usual +2 / -1 / -2.
	keyTarget = {
		[1682] = 1683, [1683] = 1684, [1684] = 1683,
		[1691] = 1692, [1692] = 1693, [1693] = 1692,
		[5006] = 1630, [5007] = 1633,
	},
}
