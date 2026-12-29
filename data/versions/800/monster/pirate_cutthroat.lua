-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate cutthroat.xml.
return {
  schema = 1,
  name = "pirate cutthroat",
  description = "a pirate cutthroat",
  race = "blood",
  experience = 175,
  speed = 71,
  mana_cost = 495,
  health = 325,
  max_health = 325,
  outfit = {
    look_type = 96,
    corpse = 6080,
  },
  change_target = { chance = 100, interval = 1000 },
  target_strategy = { nearest = 0, weakest = 100, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = true,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 75,
      attack = 40,
      poison_cycles = 80,
    },
    {
      name = "fire",
      delay = 34,
      min = 0,
      max = -95,
      range = 1,
      radius = 1,
      target = true,
      effect = "explosion",
    },
  },
  defenses = {
    armor = 25,
    defense = 23,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Give up!", yell = false },
    { text = "Hiyaa!", yell = false },
    { text = "Plundeeeeer!", yell = false },
  },
  loot = {
    { id = 3031, chance = 32600, count_max = 49 }, -- gold coin
    { id = 5710, chance = 2300 }, -- light shovel
    { id = 5927, chance = 1500 }, -- pirate bag
    { id = 3409, chance = 3300 }, -- steel shield
    { id = 5090, chance = 1300 }, -- treasure map
    { id = 3377, chance = 3300 }, -- scale armor
    { id = 6098, chance = 1100 }, -- eye patch
    { id = 5918, chance = 1600 }, -- pirate knee breeches
    { id = 6126, chance = 900 }, -- peg leg
    { id = 6097, chance = 1000 }, -- hook
    { id = 5552, chance = 600 }, -- rum flask
    { id = 5792, chance = 500 }, -- dice
  },
}
