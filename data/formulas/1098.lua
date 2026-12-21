-- Adjustable 10.98 mechanics: the numbers behind damage, armor, magic, speed, death and
-- experience. Omitted keys keep the built-in profile, and the server logs a warning at start
-- for any key or value it does not know. Which features an era has follows the client version
-- and is not set here.

formulas = {
  -- Weapon hits and defense rolls.
  combat = {
    -- Player weapon max: attack * (skill * skillMult + skillBase) / divisor + level / levelDiv.
    -- Distance attacks roll from level / distanceMinLevelDiv instead of 0. A div of 0 turns
    -- that term off. These are the theorized post-8.0 numbers. 7.72 is skillMult 5,
    -- skillBase 50, divisor 100, both divs 0.
    weapon = { skillMult = 1, skillBase = 4, divisor = 14, levelDiv = 5, distanceMinLevelDiv = 5 },
    -- Monster attacks and every defense roll: value * (skill * skillMult + skillBase) / 100.
    -- Each die rolls 0..randomMax, for players too.
    roll = { skillMult = 5, skillBase = 50, randomMax = 99 },
    -- Multipliers for offensive and defensive stance. Balanced stance stays at 1.
    fightModes = {
      offensiveAtk = 1.20, defensiveAtk = 0.60,
      offensiveDef = 0.60, defensiveDef = 1.80,
    },
    vocationMultipliers = true, -- apply each vocation's meleeDamage and distDamage to weapon hits
    defenseGateMs = 2000, -- minimum time between defense rolls
  },

  -- Armor. "randomized" takes armor / divisor plus a roll of that size once the armor is at
  -- least minForRandom. "full" subtracts the whole armor.
  armor = { mode = "randomized", minForRandom = 2, divisor = 2 },

  -- Spells and runes.
  magic = {
    -- Additive: floor(level / levelDiv) + magicLevel * c + y. c and y come from the spell.
    -- levelMult and magicMult apply only when a spell still uses scale mode.
    spell = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3 },
    -- Healing spells and runes (8.1 onwards): floor(level / levelDiv) + magicLevel * x + y,
    -- x and y from the spell.
    heal = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3 },
    -- Berserk (exori). "classic" is 7.72: magic-level damage times level / 25, costing
    -- level * 4 mana. "weapon" is the 8.0 summer update rework: a flat mana cost and a uniform
    -- roll between level / levelDiv + skill * attack * minMult + minBase and the same with
    -- maxMult and maxBase, using the skill and attack of the weapon in hand. These numbers
    -- are a theory (no CipSoft source).
    berserk = {
      mode = "weapon", mana = 115, levelDiv = 5,
      minMult = 0.03, minBase = 7, maxMult = 0.05, maxBase = 11,
    },
  },

  -- Walking speed.
  speed = {
    player = "retail", -- "classic" linear, "retail" logarithmic, "balanced" diminishing
  },

  -- What a death costs.
  death = {
    model = "curve", -- "curve" scales with level, "flat" is the 7.72 percent loss
  },

  -- Experience and stamina.
  experience = {
    -- Pool size in hours. Rest recovers one minute per regenSeconds. 0 hours turns it off.
    stamina = { hours = 56, regenSeconds = 180 },
  },
}

-- A global function named getWeaponDamage, getArmorReduction, getDefense, getAttackSpeed,
-- getStepDuration, getExperienceForLevel, getReqSkillTries, getSpellDamage or getConditionTick
-- replaces that built-in formula.
