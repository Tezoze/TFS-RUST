-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/defiler.xml.
return {
  schema = 1,
  name = "defiler",
  description = "a defiler",
  race = "venom",
  experience = 3700,
  speed = 115,
  mana_cost = 0,
  health = 3650,
  max_health = 3650,
  outfit = {
    look_type = 238,
    corpse = 6532,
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
    run_health = 85,
  },
  attacks = {
    {
      name = "melee",
      skill = 50,
      attack = 80,
      poison_cycles = 150,
    },
    {
      name = "poison",
      delay = 20,
      min = -160,
      max = -270,
      range = 7,
      shoot = "poison",
    },
    {
      name = "poisoncondition",
      delay = 15,
      min = -400,
      max = -640,
      range = 7,
      radius = 7,
      cycle = 70,
      target = false,
      effect = "greenspark",
    },
    {
      name = "poison",
      delay = 20,
      min = -120,
      max = -170,
      radius = 3,
      target = false,
      effect = "poison",
    },
    {
      name = "poisoncondition",
      delay = 10,
      min = -500,
      max = -1000,
      length = 8,
      spread = 3,
      cycle = 70,
      effect = "poison",
    },
    {
      name = "speed",
      delay = 15,
      length = 8,
      spread = 3,
      duration = 15000,
      speed = -100,
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 280,
        max = 350,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Blubb", yell = false },
    { text = "Blubb Blubb", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 100000, count_max = 72 }, -- gold coin
    { id = 3035, chance = 95000, count_max = 6 }, -- platinum coin
    { id = 5944, chance = 20000 }, -- soul orb
    { id = 3034, chance = 5700 }, -- talon
    { id = 3041, chance = 300 }, -- blue gem
    { id = 3032, chance = 5300, count_max = 3 }, -- small emerald
    { id = 3030, chance = 3000, count_max = 2 }, -- small ruby
    { id = 6299, chance = 3000 }, -- death ring
    { id = 3028, chance = 2400, count_max = 2 }, -- small diamond
    { id = 3039, chance = 1500 }, -- red gem
    { id = 3037, chance = 1200 }, -- yellow gem
    { id = 3038, chance = 600 }, -- green gem
  },
}
