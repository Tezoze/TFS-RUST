-- 7.72 mechanics: the numbers behind damage, armor, magic, speed, death and experience.
--
-- How this file works:
--   * Change a number here and restart the server. Nothing else needs editing.
--   * A key you leave out keeps the server's built-in 7.72 value.
--   * A key or value the server does not know is ignored, with a warning in the start log.
--   * What the client can show follows the client version and cannot be switched here.

formulas = {
  ----------------------------------------------------------------------------------------------
  -- Weapon hits and blocking
  ----------------------------------------------------------------------------------------------
  combat = {
    -- Every weapon hit and every block (shield or weapon defense):
    --   maximum = value * (skill * skillMult + skillBase) / 100
    -- where value is the weapon's attack or the defense. The result is a random 0 to randomMax
    -- percent of that maximum. Example: attack 40 with skill 80 gives a maximum of 40 * 450 / 100 = 180.
    -- Players and monsters share this in 7.72; from 8.0 players get their own combat.weapon.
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
    -- 7.72 is damage = base * (level * 2 + magicLevel * 3) / 100.
    spell = { mode = "scale", levelMult = 2, magicMult = 3, levelDiv = 5 },

    -- Healing spells and runes. Same keys and, in 7.72, the same numbers as spell.
    heal = { mode = "scale", levelMult = 2, magicMult = 3, levelDiv = 5 },

    -- Berserk (exori). "classic" is the 7.72 spell: damage from magic level, times level / 25
    -- (magic.cc). "weapon" is the 8.0 rework; see 800.lua for its keys.
    berserk = { mode = "classic" },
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
    --   "flat":  a fixed percent, from lossPercent.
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
    -- 7.72 has no stamina. To add it, set the pool size in hours; regenSeconds is how many
    -- seconds of rest give one minute back. 800.lua lists the other stamina keys.
    stamina = { hours = 0, regenSeconds = 180 },
  },
}

-- Rules that changed between the versions and that a server may want the other way round.
rules = {
  game = {
    -- A healing or antidote rune on a square with several creatures heals its user if they stand
    -- there. false: always the creature on top, the "UH trap" of 7.4.
    healingRunesPreferCaster = true,

    -- Magic fields hurt players in full, as in 7.4. false: a field a player just laid does half.
    fieldsHurtPlayersInFull = false,

    -- Players can only move the top item of a square. false: also items under it, as in 7.4.
    onlyTopItemMoves = true,

    -- Attack spells and healing spells have separate waiting times, as from 8.1.
    spellGroups = false,

    -- Armor, shields, amulets and rings can only be put on with the level and vocation they
    -- ask for in items/items.ron, as from 8.2.
    equipmentRequirements = false,

    -- "Loot of a rat: 2 gold coins" to whoever killed a monster, as from 8.4.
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
