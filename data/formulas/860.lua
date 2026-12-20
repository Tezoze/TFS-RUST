-- Adjustable 8.60 mechanics. The 8.0 profile plus the later changes the wiki dates up to 8.60:
-- spell and heal formulas and separate spell exhaustion (8.1), death-loss curve and 42 h
-- stamina (8.41), stamina happy hours and no loot at 14 h (8.55). See docs/860/README.md.

formulas = {
  defenseGateMs = 2000, -- minimum time between defense rolls
  armor = "randomized", -- "randomized" rolls half the armor, "full" subtracts it
  distanceKeep = "perType", -- "perType" uses each monster's targetDistance; a number forces one distance
  deathPenalty = "curve", -- 8.41 curve. "flat" is the 7.72 percent loss (deathLossPercent), "curve" scales with level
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
  -- 8.1 onwards every spell and rune is floor(level / levelDiv) + magicLevel * x + y, x and y from
  -- the spell (TibiaWiki "Formulae" rev 322095, 2010-08-22). levelMult, magicMult, magicBase and
  -- levelAddDiv are only used by "scale" mode.
  spell = { mode = "additive", levelDiv = 5 },
  -- Healing spells and runes (8.1 onwards): floor(level / levelDiv) + magicLevel * x + y, x and y from the spell.
  heal = { mode = "additive", levelDiv = 5, levelMult = 2, magicMult = 3 },
  -- 8.1 separate exhaustion: attack spells and runes exhaust each other for 2 s, healing and
  -- support spells and runes each other for 1 s (TibiaWiki "Exhaust" rev 200405, 2008-11-30).
  -- false is the one shared 7.72 spell clock.
  spellGroups = true,
  -- true runs the 7.72 damage runes (magic missiles, sudden death, soulfire, fireballs, explosion)
  -- with their 7.72 formulas. 8.1 runes use the formulas in their scripts.
  classicDamageRunes = false,
  -- 8.6: no loot bags, a dead monster's loot lies loose in its corpse. false keeps the 7.72 bag.
  corpseLootLoose = true,
  -- Heal Friend (exura sio, 8.1): floor(level / 5) + magicLevel * x, x rolled from magicMin to magicMax.
  -- false keeps the 7.72 roll.
  healFriend = { magicMin = 10, magicMax = 14 },
  -- 8.4 buff spells (utito/utamo tempo, utito/utamo tempo san, the four "mas sio" party spells)
  -- and timed skill and magic-level conditions from scripts (the skill potions).
  buffSpells = true,
  skillConditions = true, -- 8.0 skill potions (also on through buffSpells)
  -- 8.4: in group mode attack spells and runes hold the next weapon swing for their exhaust;
  -- healing and support spells do not (tibia.com news 890).
  attackSpellsDelaySwing = true,
  -- Haste speed: base speed * 1.3 - haste, strong haste: base speed * 1.7 - strongHaste
  -- (TibiaWiki "Formulae" rev 322095, 2010-08-22). false keeps the 7.72 30% and 70%.
  hasteOffsets = { haste = 24, strongHaste = 56 },
  -- 8.6: a cast shows the spell's words (plus its quoted parameter), not what was typed.
  unifiedSpellText = true,
  -- Summer 2007 (8.0): Find Person costs its mana even when the name is not online, and Heal Friend
  -- does not heal through walls (TibiaWiki "Find Person" rev 257871, "Heal Friend" rev 277544).
  spellRules2007 = true,
  -- Berserk (exori). "classic" is 7.72: magic-level damage times level / 25, costing level * 4 mana.
  -- "weapon" is the 8.0 summer update rework: a flat mana cost and a uniform roll between
  -- level / levelDiv + skill * attack * minMult + minBase and the same with maxMult and maxBase,
  -- using the skill and attack of the weapon in hand. These numbers are a theory (no CipSoft source).
  berserk = { mode = "weapon", mana = 115, levelDiv = 5, minMult = 0.03, minBase = 7, maxMult = 0.05, maxBase = 11 },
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
  -- 8.41: 42 h pool; regeneration only while logged off (regenOnline = false), starting after
  -- offlineDelaySeconds, one minute per regenSeconds, and one minute per happyHour.regenSeconds
  -- in the top happyHour.minutes of the pool, where premium players get expPercent more
  -- experience (rounded down). 8.55: the band is two hours, regenerates at one minute per
  -- 10 minutes, and the loot is destroyed when the top damage dealer has noLootMinutes or fewer.
  stamina = {
    hours = 42, regenSeconds = 180, drainSeconds = 60,
    offlineDelaySeconds = 600, regenOnline = false, noLootMinutes = 840,
    halfExpMinutes = 840, -- 7.8: half experience in the last 14 hours, none at 0
    -- Stamina is spent only on creature kills that give experience, at least killMinutes per
    -- kill, then one minute per minute of hunting; 0 = spent while in combat (drainSeconds).
    killMinutes = 2,
    happyHour = { minutes = 120, regenSeconds = 600, expPercent = 50 },
  },
  -- 8.1 shared experience (even split, rounded up); 8.4: +5% for creatures over 20 exp.
  sharedExperience = { enabled = true, bonusPercent = 5, bonusAboveExp = 20 },
  lootMessage = true, -- "Loot of ...: ..." to the corpse owner or their party (8.4, 8.5)
  -- Banker NPCs (docs/860/BANK_860.md). juniorLimit: most gold a character without a vocation
  -- may keep in the bank (8.40, 0 = no limit). withdrawNeedsCapacity: 8.60 pays out only
  -- coins the player can carry.
  bank = { juniorLimit = 1000, withdrawNeedsCapacity = true },
  -- NPC trade window: paid with the gold carried, not the bank ("NPC Trade" rev 289772);
  -- buying in backpacks packs into backpacks (2854) at 20 gp each ("Updates/8.30" rev 267944).
  shop = { paysFromBank = false, backpack = 2854, backpackPrice = 20 },
  -- PvP, death and protection-zone rules (docs/860/README.md, TibiaWiki revisions before 2010-08-23).
  pvp = {
    lootProtectionMs = 10000, -- 7.8: only the top damage dealer or their party opens the corpse
    spawnBlockSameFloor = true, -- 7.8: players block spawns on their own floor only
    blessingDeathRules = true, -- 8.41: loss * 0.7 promoted * 0.92 per blessing; item loss by blessing count
    moveAttackDelayMs = 2000, -- 8.41: no attacks after a floor change or teleport
    blackSkullDays = 45, -- 8.5: twice the red-skull frags give a black skull instead of a ban
    killCreditAllDamageDealers = true, -- 8.5: every damage dealer of the last 60 s gets the frag
    selfDefenceWithoutPzBlock = true, -- 8.5: fighting back or hitting a party member gives no PZ block
    hardcorePvpRules = true, -- 8.53 Hardcore PvP: no experience from player kills; blessings are sold
    optionalPvpWalkThroughMs = 1000, -- 8.53: second step within this walks through characters
    stackingRules = true, -- 8.53: only the first character on a square may attack, loot or heal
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
