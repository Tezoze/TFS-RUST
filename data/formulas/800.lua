-- 8.0 mechanics: the numbers behind damage, armor, magic, speed, death and experience.
--
-- How this file works:
--   * Change a number here and restart the server. Nothing else needs editing.
--   * A key you leave out keeps the server's built-in 8.0 value.
--   * A key or value the server does not know is ignored, with a warning in the start log.
--   * What the client can show follows the client version and cannot be switched here. See docs/860/README.md.
--   * 860.lua builds on this file, so a change here also changes 8.60 unless 860.lua sets
--     that key itself.

formulas = {
  ----------------------------------------------------------------------------------------------
  -- Weapon hits and blocking
  ----------------------------------------------------------------------------------------------
  combat = {
    -- A player's weapon hit:
    --   maximum = attack * (skill * skillMult + skillBase) / divisor + level / levelDiv
    -- Example: attack 40, skill 80, level 100 gives 40 * 84 / 14 + 20 = 260.
    -- These are a best guess at the 8.0 numbers; CipSoft never published them.
    -- For 7.72 damage use skillMult 5, skillBase 50, divisor 100 and both level divs 0.
    weapon = {
      skillMult = 1,
      skillBase = 4,
      divisor = 14,
      levelDiv = 5, -- 0 removes the level bonus from the maximum
      distanceMinLevelDiv = 5, -- distance weapons hit for at least level / this; 0 = from 0
    },

    -- A monster's attack and anyone's block (shield or weapon defense):
    --   maximum = value * (skill * skillMult + skillBase) / 100
    -- where value is the attack or the defense. The result is a random 0 to randomMax percent
    -- of that maximum. Player weapon hits use the same random percent on their own maximum.
    roll = { skillMult = 5, skillBase = 50, randomMax = 99 },

    -- What a stance does to attack and defense before the roll. Balanced is always 1.
    -- Values work in steps of 0.1.
    fightModes = {
      offensiveAtk = 1.20, defensiveAtk = 0.60,
      offensiveDef = 0.60, defensiveDef = 1.80,
    },

    -- true multiplies weapon hits by the vocation's meleeDamage or distDamage (defs/vocations.lua).
    vocationMultipliers = false,

    -- After blocking a hit, a creature cannot block again for this many milliseconds.
    defenseGateMs = 2000,
  },

  ----------------------------------------------------------------------------------------------
  -- Armor
  ----------------------------------------------------------------------------------------------
  -- How much a hit loses to armor.
  --   "randomized": a random amount from armor / divisor up to just under twice that. With
  --                 divisor 2 that is between half and all of the armor. Armor below
  --                 minForRandom is subtracted whole.
  --   "full":       always the whole armor value.
  armor = { mode = "randomized", minForRandom = 2, divisor = 2 },

  ----------------------------------------------------------------------------------------------
  -- Spells and runes
  ----------------------------------------------------------------------------------------------
  magic = {
    -- Attack spells and runes. Two modes:
    --   "scale":    each spell rolls its own base damage, then
    --                 damage = base * (level * levelMult + magicLevel * magicMult + magicBase) / 100
    --                          + level / levelAddDiv        (levelAddDiv = 0 adds nothing)
    --   "additive": damage = level / levelDiv + magicLevel * x + y, with x and y set by each
    --               spell. Only this mode reads levelDiv.
    -- The 8.0 numbers below were measured from real 8.0 footage (energy wave at level 204,
    -- magic level 83 and 84).
    spell = { mode = "scale", levelMult = 0, magicMult = 4, magicBase = 25, levelAddDiv = 5, levelDiv = 5 },

    -- Healing spells and runes. Same keys as spell. 8.0 still heals with the 7.72 numbers:
    --   healing = base * (level * 2 + magicLevel * 3) / 100
    heal = { mode = "scale", levelMult = 2, magicMult = 3, magicBase = 0, levelAddDiv = 0, levelDiv = 5 },

    -- Berserk (exori).
    --   "classic": the 7.72 spell. Damage from magic level, times level / 25.
    --   "weapon":  the 8.0 rework. Hits for a random amount between
    --                level / levelDiv + skill * attack * minMult + minBase   and
    --                level / levelDiv + skill * attack * maxMult + maxBase
    --              using the skill and attack of the weapon in hand.
    -- The mana is in the spell's file. The damage numbers are a best guess, and the 8.0 Berserk script (data/versions/800) rolls its own damage, so
    -- they only matter if that script is removed.
    berserk = {
      mode = "weapon",
      levelDiv = 5,
      minMult = 0.03, minBase = 7,
      maxMult = 0.05, maxBase = 11,
    },
  },

  ----------------------------------------------------------------------------------------------
  -- Walking speed
  ----------------------------------------------------------------------------------------------
  speed = {
    -- How a player's speed grows with level.
    --   "classic":  a straight line, 2 speed per level (speed 220 at level 1). The 7.x-8.x rule.
    --   "balanced": classic up to level 251, then flattening so very high levels gain little.
    --   "retail":   the 10.x logarithmic curve.
    player = "classic",
  },

  ----------------------------------------------------------------------------------------------
  -- Death
  ----------------------------------------------------------------------------------------------
  death = {
    -- What a death costs in experience and skills.
    --   "flat":  a fixed percent, from lossPercent below.
    --   "curve": 10% up to level 24, then a smaller share the higher the level.
    model = "flat",

    -- Used by "flat": base percent, the percent for a promoted character, and how many
    -- percent each blessing takes off.
    lossPercent = { base = 10, promoted = 7, perBlessing = 1 },

    -- A character with a vocation who dies down to this level starts over without one: level 1,
    -- in Rookgaard, without their things. 0 = never.
    resetLevel = 5,
  },

  ----------------------------------------------------------------------------------------------
  -- Experience and stamina
  ----------------------------------------------------------------------------------------------
  experience = {
    -- The 7.8 stamina pool, unchanged until 8.1 (TibiaWiki "Stamina" rev 48409, 2006-08-11).
    stamina = {
      hours = 56, -- size of the pool; 0 turns stamina off
      regenSeconds = 120, -- seconds of rest that give one minute back
      offlineDelaySeconds = 0, -- time logged off before it starts coming back
      regenOnline = false, -- true also regenerates while logged in
      halfExpMinutes = 840, -- with this much left or less, kills give half experience (none at 0)
      killMinutes = 1, -- least stamina a kill that gives experience costs; 0 = spent by time in combat
    },
  },
}

-- Rule numbers that are not formulas.
rules = {
  pvp = {
    -- 7.8: for this long, only the top damage dealer or their party can open the corpse.
    lootProtectionMs = 10000,
  },

  -- 772.lua explains these.
  game = {
    healingRunesPreferCaster = true,
    fieldsHurtPlayersInFull = false,
    onlyTopItemMoves = true,
    spellGroups = false,
    equipmentRequirements = false,
    lootMessage = false,
  },
}

-- To replace a whole formula, define a global function with one of these names. The server
-- calls it instead of its own formula and uses what it returns.
--   getWeaponDamage(skill, attack, fightMode, level)   damage of a weapon hit
--   getDefense(skill, defense, fightMode)              how much a block takes off
--   getArmorReduction(armor)                           how much armor takes off
--   getAttackSpeed(vocationAttackSpeedMs)              milliseconds between attacks
--   getStepDuration(speed, groundSpeed, diagonal)      milliseconds one step takes
--   getSpellDamage(level, magicLevel, base)            what a spell or heal does
--   getExperienceForLevel(level)                       total experience a level needs
--   getReqSkillTries(skill, level)                     tries the next skill level needs
--   getConditionTick(element, round)                   damage and wait of a burn (0) or shock (1) tick
-- fightMode is 1 offensive, 2 balanced, 3 defensive.
