-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/adept of the cult.xml.
return {
  schema = 1,
  name = "adept of the cult",
  description = "an adept of the cult",
  race = "blood",
  experience = 400,
  speed = 58,
  mana_cost = 0,
  health = 430,
  max_health = 430,
  outfit = {
    look_type = 194,
    look_head = 114,
    look_body = 94,
    look_legs = 94,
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
    target_distance = 4,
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
      min = -70,
      max = -150,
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
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 17,
        min = 40,
        max = 60,
        effect = "blueshimmer",
      },
      {
        name = "invisible",
        delay = 20,
        duration = 5000,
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
  summons = {
    max = 2,
    { name = "Ghoul", delay = 10, max = 2 },
  },
  loot = {
    { id = 3053, chance = 900 }, -- time ring
    { id = 5810, chance = 1900 }, -- voodoo doll
    { id = 2843, chance = 1300 }, -- book
    { id = 3054, chance = 1500 }, -- silver amulet
    { id = 3031, chance = 22700, count_max = 60 }, -- gold coin
    { id = 3311, chance = 1400 }, -- clerical mace
    { id = 6089, chance = 1000 }, -- music sheet
    { id = 3067, chance = 700 }, -- tempest rod
    { id = 3566, chance = 600 }, -- red robe
    { id = 3030, chance = 700 }, -- small ruby
  },
}
