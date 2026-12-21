-- Adjustable 7.72 mechanics: the numbers behind damage, armor, magic, speed, death and
-- experience. Omitted keys keep the built-in profile, and the server logs a warning at start
-- for any key or value it does not know. Which features an era has follows the client version
-- and is not set here.

formulas = {
  -- Weapon hits and defense rolls.
  combat = {
    -- Weapon max is attack * (skill * skillMult + skillBase). Each die rolls 0..randomMax.
    -- Players, monsters and defense rolls all use it; 8.0 gives players their own
    -- combat.weapon numbers.
    roll = { skillMult = 5, skillBase = 50, randomMax = 99 },
    -- Multipliers for offensive and defensive stance. Balanced stance stays at 1.
    fightModes = {
      offensiveAtk = 1.20, defensiveAtk = 0.60,
      offensiveDef = 0.60, defensiveDef = 1.80,
    },
    vocationMultipliers = false, -- apply each vocation's meleeDamage and distDamage to weapon hits
    defenseGateMs = 2000, -- minimum time between defense rolls
  },

  -- Armor. "randomized" takes armor / divisor plus a roll of that size once the armor is at
  -- least minForRandom. "full" subtracts the whole armor.
  armor = { mode = "randomized", minForRandom = 2, divisor = 2 },

  -- Spells and runes.
  magic = {
    -- Scale: damage * (level * levelMult + magicLevel * magicMult) / 100. levelDiv is used by
    -- "additive" mode.
    spell = { mode = "scale", levelMult = 2, magicMult = 3, levelDiv = 5 },
    heal = { mode = "scale", levelMult = 2, magicMult = 3, levelDiv = 5 }, -- healing spells and runes
    berserk = { mode = "classic" }, -- exori: magic-level damage times level / 25, level * 4 mana (magic.cc)
  },

  -- Walking speed.
  speed = {
    player = "classic", -- "classic" linear, "retail" logarithmic, "balanced" diminishing
  },

  -- What a death costs.
  death = {
    model = "flat", -- "flat" is the 7.72 lossPercent, "curve" scales with level
    -- Percent lost from experience and skills. Promoted characters use promoted. Each blessing
    -- subtracts perBlessing.
    lossPercent = { base = 10, promoted = 7, perBlessing = 1 },
  },

  -- Experience and stamina.
  experience = {
    -- Pool size in hours. Rest recovers one minute per regenSeconds. 0 hours turns it off.
    stamina = { hours = 0, regenSeconds = 180 },
  },
}

-- A global function named getWeaponDamage, getArmorReduction, getDefense, getAttackSpeed,
-- getStepDuration, getExperienceForLevel, getReqSkillTries, getSpellDamage or getConditionTick
-- replaces that built-in formula.
