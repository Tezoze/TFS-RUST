-- Adjustable 8.0 mechanics: the numbers behind damage, armor, magic, speed, death and
-- experience, plus a few rule numbers in `rules`. Spell and player weapon damage use the
-- post-8.0 formulas; stamina is the 7.8 pool. Omitted keys keep the built-in profile, and the
-- server logs a warning at start for any key or value it does not know. Which features an era
-- has follows the client version and is not set here (docs/860/README.md). 860.lua builds on
-- this file.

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
    vocationMultipliers = false, -- apply each vocation's meleeDamage and distDamage to weapon hits
    defenseGateMs = 2000, -- minimum time between defense rolls
  },

  -- Armor. "randomized" takes armor / divisor plus a roll of that size once the armor is at
  -- least minForRandom. "full" subtracts the whole armor.
  armor = { mode = "randomized", minForRandom = 2, divisor = 2 },

  -- Spells and runes.
  magic = {
    -- Every spell and rune keeps its 7.72 base and variation roll. The result is scaled by
    -- (level * levelMult + magicLevel * magicMult + magicBase) / 100, then level / levelAddDiv
    -- is added. Measured from real 8.0 footage (energy wave, level 204, magic level 83 and 84).
    -- levelAddDiv = 0 turns the level bonus off. levelDiv is only used by "additive" mode.
    spell = { mode = "scale", levelMult = 0, magicMult = 4, magicBase = 25, levelAddDiv = 5, levelDiv = 5 },
    -- Healing spells and runes keep the 7.72 formula in 8.0:
    -- (base ± variation) * (level * 2 + magicLevel * 3) / 100. Heals only moved to
    -- level / 5 + magicLevel * x + y in 8.1. Same keys as spell.
    heal = { mode = "scale", levelMult = 2, magicMult = 3, magicBase = 0, levelAddDiv = 0, levelDiv = 5 },
    -- Berserk (exori). "classic" is 7.72: magic-level damage times level / 25, costing
    -- level * 4 mana. "weapon" is the 8.0 summer update rework: a flat mana cost and a uniform
    -- roll between level / levelDiv + skill * attack * minMult + minBase and the same with
    -- maxMult and maxBase, using the skill and attack of the weapon in hand. These numbers
    -- are a theory (no CipSoft source). mana is what "exori" costs: 120 in 8.0 (TibiaWiki
    -- "Berserk" rev 120110, 2007-08-29). The 8.0 Berserk script (data/versions/800) rolls its
    -- own damage, so the rest only matters without it.
    berserk = {
      mode = "weapon", mana = 120, levelDiv = 5,
      minMult = 0.03, minBase = 7, maxMult = 0.05, maxBase = 11,
    },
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
    -- Pool size in hours. 0 hours turns it off.
    -- 7.8 (TibiaWiki "Stamina" rev 48409, 2006-08-11, unchanged until 8.1): 56 hours; the last
    -- 14 give half experience and none at 0; it comes back only while logged off, one minute
    -- per two minutes (regenSeconds); it is "only drained when you are gaining experience after
    -- killing a monster": at least killMinutes per kill, then one minute per minute of hunting
    -- (the page gives no minimum). regenOnline = true and killMinutes = 0 bring back rest regen
    -- and combat drain.
    stamina = {
      hours = 56, regenSeconds = 120,
      offlineDelaySeconds = 0, regenOnline = false,
      halfExpMinutes = 840,
      killMinutes = 1,
    },
  },
}

-- A global function named getWeaponDamage, getArmorReduction, getDefense, getAttackSpeed,
-- getStepDuration, getExperienceForLevel, getReqSkillTries, getSpellDamage or getConditionTick
-- replaces that built-in formula.

-- Rule numbers that are not formulas.
rules = {
  pvp = {
    lootProtectionMs = 10000, -- 7.8: only the top damage dealer or their party opens the corpse for 10 s
  },
}
