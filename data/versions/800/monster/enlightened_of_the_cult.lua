-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/enlightened of the cult.xml.
return {
  schema = 1,
  name = "enlightened of the cult",
  description = "a enlightened of the cult",
  race = "blood",
  experience = 500,
  speed = 60,
  mana_cost = 0,
  health = 700,
  max_health = 700,
  outfit = {
    look_type = 193,
    corpse = 6080,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 5,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 50,
      poison_cycles = 80,
    },
    {
      name = "lifedrain",
      delay = 20,
      min = -70,
      max = -185,
      range = 3,
      target = true,
      effect = "redshimmer",
    },
    {
      name = "drunk",
      delay = 15,
      range = 7,
      duration = 5000,
      target = true,
      shoot = "energy",
      effect = "teleport",
    },
    {
      name = "physical",
      delay = 17,
      min = -70,
      max = -185,
      range = 7,
      radius = 1,
      target = true,
      shoot = "energy",
    },
    {
      name = "speed",
      delay = 10,
      range = 7,
      duration = 5000,
      speed = -80,
    },
  },
  defenses = {
    armor = 15,
    defense = 20,
    spells = {
      {
        name = "invisible",
        delay = 15,
        duration = 6000,
        effect = "blueshimmer",
      },
      {
        name = "healing",
        delay = 30,
        min = 30,
        max = 50,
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
  summons = {
    max = 2,
    { name = "Crypt Shambler", delay = 10, max = 2 },
    { name = "Ghost", delay = 10, max = 2 },
  },
  loot = {
    { id = 3031, chance = 23600, count_max = 69 }, -- gold coin
    { id = 3084, chance = 1600 }, -- protection amulet
    { id = 3051, chance = 1000 }, -- energy ring
    { id = 3567, chance = 600 }, -- blue robe
    { id = 5810, chance = 1000 }, -- voodoo doll
    { id = 3324, chance = 800 }, -- skull staff
    { id = 2843, chance = 1300 }, -- book
    { id = 3071, chance = 700 }, -- wand of inferno
    { id = 3029, chance = 1000 }, -- small sapphire
    { id = 6090, chance = 900 }, -- music sheet
    { id = 5668, chance = 500 }, -- mysterious voodoo skull
    { id = 3055, chance = 600 }, -- platinum amulet
    { id = 2995, chance = 500 }, -- piggy bank
  },
}
