-- 8.60 mechanics: the numbers that changed between 8.0 and 8.60.
--
-- How this file works:
--   * It builds on 800.lua. Every key not listed here keeps its 800.lua value, and 800.lua
--     explains what each key means.
--   * To change a number that is not listed, copy its key from 800.lua into the same table here.
--   * Change a number and restart the server. Nothing else needs editing.
--   * A key or value the server does not know is ignored, with a warning in the start log.
--   * Which features 8.60 has (spells, rules, client behaviour) follows the client version and
--     cannot be switched here. See docs/860/README.md.

formulas = {
  base = 800, -- the file this one builds on

  ----------------------------------------------------------------------------------------------
  -- Spells and runes
  ----------------------------------------------------------------------------------------------
  magic = {
    -- 8.1 moved every attack spell and rune to "additive":
    --   damage = level / levelDiv + magicLevel * x + y, with x and y set by each spell
    -- (TibiaWiki "Formulae" rev 322095, 2010-08-22). The four "scale" keys are not used in
    -- this mode; they are reset here so the 8.0 numbers do not carry over.
    spell = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3, magicBase = 0, levelAddDiv = 0 },

    -- 8.1 moved healing spells and runes to the same formula.
    heal = { mode = "additive", levelDiv = 5 },

    -- Heal Friend (exura sio), 8.1:
    --   healing = level / 5 + magicLevel * x, with x random between magicMin and magicMax
    -- Set healFriend = false to go back to the 7.72 roll.
    healFriend = { magicMin = 10, magicMax = 14 },

    -- Berserk (exori) costs 115 mana in 8.60, down from 120 in 8.0.
    berserk = { mana = 115 },
  },

  ----------------------------------------------------------------------------------------------
  -- Walking speed
  ----------------------------------------------------------------------------------------------
  speed = {
    -- What haste spells give:
    --   Haste:        speed * 1.3 - haste
    --   Strong Haste: speed * 1.7 - strongHaste
    -- (TibiaWiki "Formulae" rev 322095, 2010-08-22). Set hasteOffsets = false for the 7.72
    -- plain 30% and 70%.
    hasteOffsets = { haste = 24, strongHaste = 56 },
  },

  ----------------------------------------------------------------------------------------------
  -- Death
  ----------------------------------------------------------------------------------------------
  death = {
    -- 8.41: the loss is 10% up to level 24 and a smaller share the higher the level. A
    -- promotion multiplies it by 0.7 and each blessing by 0.92.
    model = "curve",
  },

  ----------------------------------------------------------------------------------------------
  -- Experience and stamina
  ----------------------------------------------------------------------------------------------
  experience = {
    -- 8.4 party bonus: a kill worth more than bonusAboveExp experience gives the party
    -- bonusPercent more to share.
    shared = { bonusPercent = 5, bonusAboveExp = 20 },

    -- The 8.41 stamina pool with the 8.55 happy hours.
    stamina = {
      hours = 42, -- size of the pool
      regenSeconds = 180, -- seconds of rest that give one minute back
      offlineDelaySeconds = 600, -- time logged off before it starts coming back
      noLootMinutes = 840, -- 8.55: with this much left or less, kills drop no loot
      killMinutes = 2, -- least stamina a kill that gives experience costs
      -- 8.55: the top of the pool. While stamina is in the last `minutes`, premium players
      -- get expPercent more experience, and that part comes back more slowly.
      happyHour = { minutes = 120, regenSeconds = 600, expPercent = 50 },
    },
  },
}

-- Rule numbers that are not formulas.
rules = {
  -- 8.40: the most gold a character without a vocation can keep in the bank. 0 = no limit.
  -- See docs/860/BANK_860.md.
  bank = { juniorLimit = 1000 },

  -- 8.30: "buy with backpacks" in the NPC trade window packs purchases into this backpack
  -- item and charges backpackPrice gold for each one.
  shop = { backpack = 2854, backpackPrice = 20 },

  pvp = {
    moveAttackDelayMs = 2000, -- 8.41: no attacking for this long after a floor change or teleport
    blackSkullDays = 45, -- 8.5: how long a black skull lasts; 0 = no black skulls
    optionalPvpWalkThroughMs = 1000, -- 8.53: a second step within this time walks through a character
  },
}
