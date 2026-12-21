-- Adjustable 8.60 mechanics. This file builds on 800.lua and lists only the numbers that
-- changed after 8.0, up to 8.60: spell and heal formulas (8.1), death-loss curve and 42 h
-- stamina (8.41), stamina happy hours and no loot at 14 h (8.55). See docs/860/README.md.
--
-- To change a number that is not listed here, add the key under the same table as in 800.lua.
-- The server logs a warning at start for any key or value it does not know. Which features
-- 8.60 has follows the client version and is not set here.

formulas = {
  base = 800, -- start from data/formulas/800.lua

  -- Spells and runes.
  magic = {
    -- 8.1 onwards every spell and rune is floor(level / levelDiv) + magicLevel * x + y, x and
    -- y from the spell (TibiaWiki "Formulae" rev 322095, 2010-08-22). The other keys are only
    -- read in "scale" mode; they are set back from the 8.0 numbers to the 7.72 ones.
    spell = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3, magicBase = 0, levelAddDiv = 0 },
    -- Healing spells and runes, the same formula as spell (8.1 onwards).
    heal = { mode = "additive", levelDiv = 5 },
    -- Heal Friend (exura sio, 8.1): floor(level / 5) + magicLevel * x, x rolled from magicMin
    -- to magicMax. false keeps the 7.72 roll.
    healFriend = { magicMin = 10, magicMax = 14 },
    berserk = { mana = 115 }, -- what "exori" costs in 8.60; 120 in 8.0
  },

  -- Walking speed.
  speed = {
    -- Haste: base speed * 1.3 - haste. Strong haste: base speed * 1.7 - strongHaste
    -- (TibiaWiki "Formulae" rev 322095, 2010-08-22). false keeps the 7.72 30% and 70%.
    hasteOffsets = { haste = 24, strongHaste = 56 },
  },

  -- What a death costs.
  death = {
    model = "curve", -- 8.41: the loss scales with level. "flat" is the 7.72 lossPercent
  },

  -- Experience and stamina.
  experience = {
    -- 8.4 shared experience: bonusPercent more for creatures worth over bonusAboveExp.
    shared = { bonusPercent = 5, bonusAboveExp = 20 },
    -- 8.41: 42 h pool; regeneration only while logged off, starting after offlineDelaySeconds,
    -- one minute per regenSeconds, and one minute per happyHour.regenSeconds in the top
    -- happyHour.minutes of the pool, where premium players get expPercent more experience
    -- (rounded down). 8.55: the band is two hours, regenerates at one minute per 10 minutes,
    -- and the loot is destroyed when the top damage dealer has noLootMinutes or fewer.
    stamina = {
      hours = 42, regenSeconds = 180, offlineDelaySeconds = 600, noLootMinutes = 840,
      killMinutes = 2, -- stamina spent per kill that gives experience, at least
      happyHour = { minutes = 120, regenSeconds = 600, expPercent = 50 },
    },
  },
}

-- Rule numbers that are not formulas.
rules = {
  -- Banker NPCs (docs/860/BANK_860.md): most gold a character without a vocation may keep in
  -- the bank (8.40, 0 = no limit).
  bank = { juniorLimit = 1000 },
  -- NPC trade window: buying in backpacks packs into backpacks (2854) at 20 gp each
  -- ("Updates/8.30" rev 267944).
  shop = { backpack = 2854, backpackPrice = 20 },
  pvp = {
    moveAttackDelayMs = 2000, -- 8.41: no attacks after a floor change or teleport
    blackSkullDays = 45, -- 8.5: twice the red-skull frags give a black skull instead of a ban
    optionalPvpWalkThroughMs = 1000, -- 8.53: second step within this walks through characters
  },
}
