-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/ice witch.xml.
return {
  schema = 1,
  name = "ice witch",
  description = "an ice witch",
  race = "blood",
  experience = 580,
  speed = 57,
  mana_cost = 0,
  health = 650,
  max_health = 650,
  outfit = {
    look_type = 149,
    look_head = 0,
    look_body = 47,
    look_legs = 105,
    look_feet = 105,
    look_addons = 0,
    corpse = 6081,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 4,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 30,
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -100,
      length = 8,
      spread = 3,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 20,
      min = 0,
      max = -110,
      range = 7,
      shoot = "snowball",
    },
    {
      name = "physical",
      delay = 10,
      min = -50,
      max = -124,
      length = 8,
      spread = 3,
      effect = "poff",
    },
    {
      name = "outfit",
      delay = 10,
      range = 7,
      duration = 4000,
      item = 7172,
      effect = "blueshimmer",
    },
    {
      name = "speed",
      delay = 15,
      range = 7,
      duration = 20000,
      speed = -45,
      effect = "poff",
    },
  },
  defenses = {
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 15,
        min = 90,
        max = 120,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  elements = {
    fire = 50,
    earth = 60,
    energy = 110,
  },
  voices = {
    { text = "So you think you are cool?", yell = false },
    { text = "I hope it is not too cold for you! HeHeHe.", yell = false },
    { text = "Freeze!", yell = false },
  },
  loot = {
    { id = 3031, chance = 29600, count_max = 90 }, -- gold coin
    { id = 7441, chance = 10000 }, -- ice cube
    { id = 3732, chance = 1300 }, -- green mushroom
    { id = 3311, chance = 900 }, -- clerical mace
    { id = 237, chance = 800 }, -- sand
    { id = 7290, chance = 500 }, -- shard
    { id = 3574, chance = 400 }, -- mystic turban
    { id = 7449, chance = 300 }, -- crystal sword
    { id = 7387, chance = 300 }, -- diamond sceptre
    { id = 819, chance = 200 }, -- ice
    { id = 7459, chance = 900 }, -- pair of earmuffs
  },
}
