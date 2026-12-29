-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/hellhound.xml.
return {
  schema = 1,
  name = "hellhound",
  description = "a hellhound",
  race = "blood",
  experience = 6800,
  speed = 140,
  mana_cost = 0,
  health = 7500,
  max_health = 7500,
  outfit = {
    look_type = 240,
    corpse = 6331,
  },
  change_target = { chance = 10, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 70,
      attack = 130,
      poison_cycles = 800,
    },
    {
      name = "poison",
      delay = 5,
      min = -300,
      max = -700,
      length = 8,
      spread = 3,
      effect = "poison",
    },
    {
      name = "physical",
      delay = 10,
      min = -395,
      max = -498,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "fire",
      delay = 10,
      min = -350,
      max = -660,
      length = 8,
      spread = 3,
      effect = "firearea",
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -350,
      max = -976,
      length = 8,
      spread = 3,
      effect = "redshimmer",
    },
    {
      name = "fire",
      delay = 10,
      min = -200,
      max = -403,
      radius = 1,
      target = true,
      effect = "fire",
    },
    {
      name = "poison",
      delay = 5,
      min = -300,
      max = -549,
      range = 7,
      shoot = "poison",
      effect = "poison",
    },
  },
  defenses = {
    armor = 40,
    defense = 40,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 70,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 20,
        min = 220,
        max = 425,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "GROOOWL!", yell = false },
    { text = "GRRRRR!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 7 }, -- platinum coin
    { id = 3582, chance = 30900, count_max = 14 }, -- ham
    { id = 3027, chance = 9400, count_max = 4 }, -- black pearl
    { id = 3116, chance = 1000 }, -- big bone
    { id = 6558, chance = 31000, count_max = 2 }, -- concentrated demonic blood
    { id = 3281, chance = 900 }, -- giant sword
    { id = 5944, chance = 53000 }, -- soul orb
    { id = 3318, chance = 10800 }, -- knight axe
    { id = 3271, chance = 16300 }, -- spike sword
    { id = 6553, chance = 400 }, -- ruthless axe
    { id = 3280, chance = 6900 }, -- fire sword
    { id = 4871, chance = 100 }, -- explorer brooch
    { id = 3071, chance = 9000 }, -- wand of inferno
  },
}
