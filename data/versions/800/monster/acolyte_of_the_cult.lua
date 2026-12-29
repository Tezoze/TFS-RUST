-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/acolyte of the cult.xml.
return {
  schema = 1,
  name = "acolyte of the cult",
  description = "an acolyte of the cult",
  race = "blood",
  experience = 300,
  speed = 60,
  mana_cost = 0,
  health = 390,
  max_health = 390,
  outfit = {
    look_type = 194,
    look_head = 114,
    look_body = 121,
    look_legs = 121,
    look_feet = 57,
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
    can_push_creatures = false,
    target_distance = 5,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 50,
      poison_cycles = 40,
    },
    {
      name = "lifedrain",
      delay = 15,
      min = -60,
      max = -120,
      range = 7,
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
  },
  defenses = {
    armor = 10,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 17,
        min = 40,
        max = 60,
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
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Praise voodoo!", yell = false },
  },
  summons = {
    max = 2,
    { name = "Skeleton", delay = 10, max = 2 },
  },
  loot = {
    { id = 3085, chance = 1400 }, -- dragon necklace
    { id = 2843, chance = 1300 }, -- book
    { id = 5810, chance = 1400 }, -- voodoo doll
    { id = 6088, chance = 1000 }, -- music sheet
    { id = 3282, chance = 5600 }, -- morning star
    { id = 3052, chance = 900 }, -- life ring
    { id = 3031, chance = 24000, count_max = 40 }, -- gold coin
    { id = 3032, chance = 1000 }, -- small emerald
    { id = 3065, chance = 700 }, -- quagmire rod
  },
}
