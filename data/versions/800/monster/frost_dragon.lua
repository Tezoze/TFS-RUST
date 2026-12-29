-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/frost dragon.xml.
return {
  schema = 1,
  name = "frost dragon",
  description = "a frost dragon",
  race = "undead",
  experience = 2100,
  speed = 68,
  mana_cost = 0,
  health = 1800,
  max_health = 1800,
  outfit = {
    look_type = 248,
    corpse = 7091,
  },
  change_target = { chance = 5, interval = 1000 },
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
    run_health = 250,
  },
  attacks = {
    {
      name = "melee",
      skill = 57,
      attack = 67,
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -175,
      max = -380,
      length = 8,
      spread = 3,
      target = false,
      effect = "poff",
    },
    {
      name = "speed",
      delay = 5,
      radius = 3,
      duration = 12000,
      speed = -85,
      target = false,
      effect = "poff",
    },
    {
      name = "speed",
      delay = 15,
      length = 7,
      spread = 3,
      duration = 18000,
      speed = -100,
      target = false,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 5,
      min = -60,
      max = -120,
      radius = 3,
      target = false,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 10,
      min = -100,
      max = -240,
      radius = 4,
      target = true,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 5,
      min = 0,
      max = -220,
      length = 1,
      spread = 0,
      target = false,
      effect = "poff",
    },
    {
      name = "speed",
      delay = 20,
      radius = 4,
      duration = 12000,
      speed = -75,
      target = true,
      effect = "poff",
    },
  },
  defenses = {
    armor = 45,
    defense = 45,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 150,
        max = 200,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 82,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  elements = {
    physical = 90,
  },
  voices = {
    { text = "YOU WILL FREEZE!", yell = true },
    { text = "ZCHHHHH!", yell = true },
    { text = "I am so cool", yell = false },
    { text = "Chill out!.", yell = false },
  },
  loot = {
    { id = 3031, chance = 33000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 33000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 33000, count_max = 42 }, -- gold coin
    { id = 3583, chance = 80300, count_max = 5 }, -- dragon ham
    { id = 3450, chance = 6000, count_max = 6 }, -- power bolt
    { id = 3732, chance = 12000 }, -- green mushroom
    { id = 2842, chance = 8500 }, -- book
    { id = 3029, chance = 5200 }, -- small sapphire
    { id = 7441, chance = 4000 }, -- ice cube
    { id = 3051, chance = 5000 }, -- energy ring
    { id = 2903, chance = 3000 }, -- golden mug
    { id = 7290, chance = 500 }, -- shard
    { id = 3061, chance = 500 }, -- life crystal
    { id = 3386, chance = 100 }, -- dragon scale mail
    { id = 3373, chance = 400 }, -- strange helmet
    { id = 3392, chance = 200 }, -- royal helmet
    { id = 3428, chance = 300 }, -- tower shield
    { id = 7402, chance = 100 }, -- dragon slayer
    { id = 3284, chance = 300 }, -- ice rapier
  },
}
