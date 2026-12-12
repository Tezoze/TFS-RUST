-- Adjustable 1098 mechanics. Omitted keys keep the built-in profile.

formulas = {
  defenseGateMs = 2000, -- minimum time between defense rolls
  armor = "randomized", -- "randomized" rolls half the armor, "full" subtracts it
  distanceKeep = "perType", -- "perType" uses each monster's targetDistance; a number forces one distance
  deathPenalty = "curve", -- "flat" is the 7.72 percent loss (deathLossPercent), "curve" scales with level
  vocationDamageMultipliers = true, -- apply each vocation's meleeDamage and distDamage to weapon hits
  -- Monster attacks and every defense roll: value * (skill * skillMult + skillBase) / 100.
  -- Each die rolls 0..randomMax, for players too.
  damageTuning = {
    skillMult = 5,
    skillBase = 50,
    randomMax = 99,
  },
  -- Player weapon max: attack * (skill * skillMult + skillBase) / divisor + level / levelDiv.
  -- Distance attacks roll from level / distanceMinLevelDiv instead of 0. A div of 0 turns that term off.
  -- These are the theorized post-8.0 numbers. 7.72 is skillMult 5, skillBase 50, divisor 100, both divs 0.
  attackTuning = {
    skillMult = 1,
    skillBase = 4,
    divisor = 14,
    levelDiv = 5,
    distanceMinLevelDiv = 5,
  },
  -- Used when armor is "randomized" and armor >= minArmorForRandom: (armor / divisor) plus a roll of that size.
  armorTuning = {
    minArmorForRandom = 2,
    divisor = 2,
  },
  -- Multipliers for offensive and defensive stance. Balanced stance stays at 1.
  fightModes = {
    offensiveAtk = 1.20, defensiveAtk = 0.60,
    offensiveDef = 0.60, defensiveDef = 1.80,
  },
  expAttributionRounds = 60, -- combat rounds that still count toward kill experience
  combatListSlots = 20, -- creatures remembered on one combat list
  corpseDecayOffsetMs = 30000, -- milliseconds added before a generic corpse decays
  classicEquipmentSlots = false, -- hands require a weapon or a shield
  buyHouseCommand = true, -- the pack's !buyhouse talkaction is available
  conjureFromHandsOnly = true, -- conjure reagents must be in the hands
  undergroundSeesSurface = true, -- an underground viewer can see the surface
  damageTextFormat = "attackerAttribution", -- name the attacker in the damage line
  -- Additive: floor(level / levelDiv) + magicLevel * c + y. c and y come from the spell.
  -- levelMult and magicMult apply only when a spell still uses scale mode.
  spell = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3 },
  -- Healing spells and runes (8.1 onwards): floor(level / levelDiv) + magicLevel * x + y, x and y from the spell.
  heal = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3 },
  -- Berserk (exori). "classic" is 7.72: magic-level damage times level / 25, costing level * 4 mana.
  -- "weapon" is the 8.0 summer update rework: a flat mana cost and a uniform roll between
  -- level / levelDiv + skill * attack * minMult + minBase and the same with maxMult and maxBase,
  -- using the skill and attack of the weapon in hand. These numbers are a theory (no CipSoft source).
  berserk = { mode = "weapon", mana = 115, levelDiv = 5, minMult = 0.03, minBase = 7, maxMult = 0.05, maxBase = 11 },
  pvpExpCap = { num = 11, den = 10 }, -- PvP kill experience treats the victim as at most level * num / den
  playerSpeed = "retail", -- "classic" linear, "retail" logarithmic, "balanced" diminishing
  fishing = { model = "probe", diff = 80, prob = 50 },

  destroyableStone = { chance = 40, selfDamage = -50 }, -- percent chance to break the stone; damage on a miss
  otherActions = {
    changeGold = true, -- coin piles convert on use
    extraInstruments = true, -- extra instrument items have a use action
    spellbookMagicLevel = true, -- spellbook groups spells by magic level
  },
  -- Pool size in hours. Rest recovers one minute per regenSeconds. Combat spends one minute per drainSeconds. 0 hours turns it off.
  stamina = { hours = 56, regenSeconds = 180, drainSeconds = 60 },
  -- "machineGun" rolls every spell on every idle (772). "round" is one shared pass:
  -- 2000 ms adjacent, 1000 ms at range or fleeing, 4000 ms while a melee monster is still chasing.
  monsterSpells = {
    cadence = "machineGun",
  },
}

-- True when the 7.72 probe fishing roll succeeds for this skill.
function formulas.fishingSuccess(skill)
  local f = formulas.fishing
  if f.diff == 0 then
    return math.random(0, 99) <= f.prob
  end
  return skill >= math.random(0, f.diff - 1) and math.random(0, 99) <= f.prob
end
