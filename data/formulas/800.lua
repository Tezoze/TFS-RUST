-- Adjustable 8.0 mechanics. Spell and player weapon damage use the post-8.0 formulas, plus the rules
-- the wiki dates to 7.8, 7.9 and 8.0 (stamina, loot protection, spawn blocking, the 2007 spell rules,
-- skill potions). The 8.0 weapon rules (level penalty, one shield, thrown weapons stay, extra
-- defense) are built in. See docs/860/README.md.

formulas = {
  defenseGateMs = 2000, -- minimum time between defense rolls
  armor = "randomized", -- "randomized" rolls half the armor, "full" subtracts it
  distanceKeep = "perType", -- "perType" uses each monster's targetDistance; a number forces one distance
  deathPenalty = "flat", -- "flat" is the 7.72 percent loss (deathLossPercent), "curve" scales with level
  vocationDamageMultipliers = false, -- apply each vocation's meleeDamage and distDamage to weapon hits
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
  expAttributionRounds = 60, -- combat rounds that still count toward kill experience
  combatListSlots = 20, -- creatures remembered on one combat list
  corpseDecayOffsetMs = 30000, -- milliseconds added before a generic corpse decays
  classicEquipmentSlots = true, -- hands accept any pickupable item
  conjureFromHandsOnly = true, -- conjure reagents must be in the hands
  undergroundSeesSurface = true, -- an underground viewer can see the surface
  damageTextFormat = "attackerAttribution", -- name the attacker in the damage line
  -- Multipliers for offensive and defensive stance. Balanced stance stays at 1.
  fightModes = {
    offensiveAtk = 1.20, defensiveAtk = 0.60,
    offensiveDef = 0.60, defensiveDef = 1.80,
  },
  -- Every spell and rune keeps its 7.72 base and variation roll. The result is scaled by
  -- (level * levelMult + magicLevel * magicMult + magicBase) / 100, then level / levelAddDiv is added.
  -- Measured from real 8.0 footage (energy wave, level 204, magic level 83 and 84).
  -- levelAddDiv = 0 turns the level bonus off. levelDiv is only used by "additive" mode.
  spell = { mode = "scale", levelMult = 0, magicMult = 4, magicBase = 25, levelAddDiv = 5, levelDiv = 5 },
  -- Healing spells and runes keep the 7.72 formula in 8.0: (base ± variation) * (level * 2 + magicLevel * 3) / 100.
  -- Heals only moved to level / 5 + magicLevel * x + y in 8.1. Same keys as spell.
  heal = { mode = "scale", levelMult = 2, magicMult = 3, magicBase = 0, levelAddDiv = 0, levelDiv = 5 },
  -- Berserk (exori). "classic" is 7.72: magic-level damage times level / 25, costing level * 4 mana.
  -- "weapon" is the 8.0 summer update rework: a flat mana cost and a uniform roll between
  -- level / levelDiv + skill * attack * minMult + minBase and the same with maxMult and maxBase,
  -- using the skill and attack of the weapon in hand. These numbers are a theory (no CipSoft source).
  -- mana is what "exori" costs: 120 in 8.0 (TibiaWiki "Berserk" rev 120110, 2007-08-29). The 8.0
  -- Berserk script (data/versions/800) rolls its own damage, so the rest only matters without it.
  berserk = { mode = "weapon", mana = 120, levelDiv = 5, minMult = 0.03, minBase = 7, maxMult = 0.05, maxBase = 11 },
  -- Summer 2007 (8.0): Find Person costs its mana even when the name is not online, and Heal Friend
  -- does not heal through walls (TibiaWiki "Find Person" rev 111694, "Heal Friend" rev 120147).
  spellRules2007 = true,
  -- 8.0 skill potions: timed skill and magic-level conditions from scripts.
  skillConditions = true,
  pvpExpCap = { num = 11, den = 10 }, -- PvP kill experience treats the victim as at most level * num / den
  playerSpeed = "classic", -- "classic" linear, "retail" logarithmic, "balanced" diminishing
  -- Percent lost from experience and skills. Promoted characters use promoted. Each blessing subtracts perBlessing.
  deathLossPercent = { base = 10, promoted = 7, perBlessing = 1 },
  -- Probe catch: skill must beat a roll below diff, then a 0..99 roll must fall within prob.
  fishing = { model = "probe", diff = 80, prob = 50 },
  destroyableStone = { chance = 40, selfDamage = -50 }, -- percent chance to break the stone; damage on a miss
  -- Hit points and mana restored by an equipped regen item each tick.
  creatures = {
    itemRegenHp = 1,
    itemRegenMana = 4,
  },
  raidWaveMaxCount = 64, -- monsters spawned in one raid wave
  otherActions = {
    changeGold = false, -- coin piles convert on use
    extraInstruments = false, -- extra instrument items have a use action
    spellbookMagicLevel = false, -- spellbook groups spells by magic level
  },
  -- Pool size in hours. 0 hours turns it off.
  -- 7.8 (TibiaWiki "Stamina" rev 48409, 2006-08-11, unchanged until 8.1): 56 hours; the last 14 give
  -- half experience and none at 0; it comes back only while logged off, one minute per two minutes
  -- (regenSeconds); it is "only drained when you are gaining experience after killing a monster":
  -- at least killMinutes per kill, then one minute per minute of hunting (the page gives no minimum).
  -- regenOnline = true and killMinutes = 0 bring back rest regen and combat drain (drainSeconds).
  stamina = {
    hours = 56, regenSeconds = 120, drainSeconds = 60,
    offlineDelaySeconds = 0, regenOnline = false,
    halfExpMinutes = 840,
    killMinutes = 1,
  },
  -- PvP rules (docs/860/README.md).
  pvp = {
    lootProtectionMs = 10000, -- 7.8: only the top damage dealer or their party opens the corpse for 10 s
    spawnBlockSameFloor = true, -- 7.8: players block spawns on their own floor only
  },
  -- "machineGun" rolls every spell on every idle (772). "round" is one shared pass:
  -- 2000 ms adjacent, 1000 ms at range or fleeing, 4000 ms while a melee monster is still chasing.
  monsterSpells = {
    cadence = "machineGun",
  },
}

-- True when the probe fishing roll succeeds for this skill.
function formulas.fishingSuccess(skill)
  local f = formulas.fishing
  if f.diff == 0 then
    return math.random(0, 99) <= f.prob
  end
  return skill >= math.random(0, f.diff - 1) and math.random(0, 99) <= f.prob
end
