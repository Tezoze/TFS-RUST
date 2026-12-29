-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/nightmare.xml.
return {
  schema = 1,
  name = "nightmare",
  description = "a nightmare",
  race = "blood",
  experience = 2150,
  speed = 120,
  mana_cost = 0,
  health = 2700,
  max_health = 2700,
  outfit = {
    look_type = 245,
    corpse = 6339,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 0, most_damage = 30, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 300,
  },
  attacks = {
    {
      name = "melee",
      skill = 50,
      attack = 50,
    },
    {
      name = "physical",
      delay = 10,
      min = -120,
      max = -170,
      range = 7,
      radius = 1,
      target = true,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "poison",
      delay = 20,
      min = -150,
      max = -350,
      range = 7,
      radius = 4,
      target = true,
      shoot = "poison",
      effect = "poison",
    },
  },
  defenses = {
    armor = 25,
    defense = 25,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 60,
        max = 100,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 60,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Close your eyes... I want to show you something.", yell = false },
    { text = "I will haunt you forever!", yell = false },
    { text = "Pffffrrrrrrrrrrrr.", yell = false },
    { text = "I will make you scream.", yell = false },
    { text = "Take a ride with me.", yell = false },
    { text = "Weeeheeheeeheee!", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 55 }, -- gold coin
    { id = 3582, chance = 29000, count_max = 2 }, -- ham
    { id = 5944, chance = 20000 }, -- soul orb
    { id = 6558, chance = 19600, count_max = 2 }, -- concentrated demonic blood
    { id = 3450, chance = 9000, count_max = 4 }, -- power bolt
    { id = 3035, chance = 2500, count_max = 3 }, -- platinum coin
    { id = 6299, chance = 1200 }, -- death ring
    { id = 3432, chance = 900 }, -- ancient shield
    { id = 3371, chance = 900 }, -- knight legs
    { id = 3079, chance = 300 }, -- boots of haste
    { id = 6525, chance = 300 }, -- skeleton decoration
    { id = 5668, chance = 100 }, -- mysterious voodoo skull
    { id = 3342, chance = 9500 }, -- war axe
  },
}
