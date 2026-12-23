-- Player groups — Lua-as-data (mirrors data/defs/vocations.lua schema).
-- Replaces data/XML/groups.xml. Loaded by tfs-rust-content::groups::GroupDatabase::load
-- via the sandboxed data-Lua loader (data_lua.rs) and deserialized into `Group`.
-- C++ reference: src/groups.cpp `Groups::load`, src/const.h `PlayerFlags`.
--
-- Flag keys mirror the C++ `<flag name="..."/>` attribute names exactly (lowercased,
-- no underscores) so `flag_name_to_bit` in player/flags.rs keeps working unchanged.
--
-- A flag the server does not know gives a warning at start. Not set for any group here:
--   cansummonall      summon every monster, as many as you like
--   keepinventory     lose no items on death
--   logcommunication  write what is said to the communication log

return {
  schema = 1,
  groups = {
    {
      id = 1, name = "player", access = false,
      max_depot_items = 0, max_vip_entries = 0,
      flags = {},
    },
    {
      id = 2, name = "tutor", access = false,
      max_depot_items = 0, max_vip_entries = 0,
      flags = {
        talkorangehelpchannel = true,
        cannotbemuted = true,
      },
    },
    {
      id = 3, name = "senior tutor", access = false,
      max_depot_items = 0, max_vip_entries = 0,
      flags = {
        talkorangehelpchannel = true,
        cantalkredprivate = true,
        cantalkredchannel = true,
        cannotbemuted = true,
      },
    },
    {
      id = 4, name = "gamemaster", access = true,
      max_depot_items = 0, max_vip_entries = 200,
      flags = {
        cannotusecombat = false,
        cannotattackplayer = true,
        cannotattackmonster = false,
        cannotbeattacked = true,
        canillusionall = true,
        ignoredbymonsters = true,
        notgaininfight = true,
        -- Cast any spell without mana/soul (772 ALL_SPELLS + UNLIMITED_MANA).
        hasinfinitemana = true,
        hasinfinitesoul = true,
        hasnoexhaustion = true,
        cannotusespells = false,
        cannotpickupitem = true,
        canalwayslogin = true,
        canbroadcast = true,
        canedithouses = false,
        hasinfinitecapacity = true,
        canpushallcreatures = true,
        cantalkredprivate = true,
        cantalkredchannel = true,
        talkorangehelpchannel = true,
        setmaxspeed = true,
        ignoreprotectionzone = true,
        ignorespellcheck = true,
        cannotbemuted = true,
        isalwayspremium = true,
      },
    },
    {
      id = 5, name = "community manager", access = true,
      max_depot_items = 0, max_vip_entries = 200,
      flags = {
        cannotusecombat = false,
        cannotattackplayer = true,
        cannotattackmonster = false,
        cannotbeattacked = true,
        canillusionall = true,
        ignoredbymonsters = true,
        notgaininfight = true,
        hasinfinitemana = true,
        hasinfinitesoul = true,
        hasnoexhaustion = true,
        cannotusespells = false,
        cannotpickupitem = false,
        canalwayslogin = true,
        canbroadcast = true,
        canedithouses = false,
        hasinfinitecapacity = true,
        canpushallcreatures = true,
        cantalkredprivate = true,
        cantalkredchannel = true,
        talkorangehelpchannel = true,
        setmaxspeed = true,
        ignoreprotectionzone = true,
        ignorespellcheck = true,
        cannotbemuted = true,
        isalwayspremium = true,
      },
    },
    {
      id = 6, name = "god", access = true,
      max_depot_items = 0, max_vip_entries = 200,
      flags = {
        cannotusecombat = false,
        cannotattackplayer = true,
        cannotattackmonster = false,
        cannotbeattacked = true,
        canillusionall = true,
        ignoredbymonsters = true,
        notgaininfight = true,
        hasinfinitemana = true,
        hasinfinitesoul = true,
        hasnoexhaustion = true,
        cannotusespells = false,
        cannotpickupitem = false,
        canalwayslogin = true,
        canbroadcast = true,
        canedithouses = true,
        hasinfinitecapacity = true,
        canpushallcreatures = true,
        cantalkredprivate = true,
        cantalkredchannel = true,
        talkorangehelpchannel = true,
        setmaxspeed = true,
        ignoreprotectionzone = true,
        ignorespellcheck = true,
        cannotbemuted = true,
        isalwayspremium = true,
      },
    },
  },
}
