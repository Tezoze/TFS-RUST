-- data/monster/dharalion.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "Dharalion",
  description = "Dharalion",
  race = "blood",
  experience = 380,
  carry_strength = 800,
  speed = 72,
  mana_cost = 0,
  health = 390,
  max_health = 390,
  outfit = {
    look_type = 203,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4160,
  },
  change_target = { chance = 7 },
  target_strategy = { nearest = 10, weakest = 10, most_damage = 20, random = 60 },
  lose_target = { chance = 7 },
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
      name = "strength",
      delay = 8,
      range = 7,
      skills = 2,
      percent = -80,
      variation = 10,
      duration = 15000,
      shoot = "poison",
      effect = "poison",
    },
    {
      name = "melee",
      skill = 30,
      attack = 28,
      skill_factor = 1500,
      skill_next_level = 100,
      skill_add_count = 1,
    },
    {
      name = "physical",
      delay = 10,
      min = -130,
      max = -150,
      range = 7,
      shoot = "death",
    },
    {
      name = "energy",
      delay = 8,
      min = -70,
      max = -90,
      range = 7,
      shoot = "energy",
      effect = "energy",
    },
    {
      name = "manadrain",
      delay = 7,
      min = -30,
      max = -60,
      range = 7,
    },
  },
  defenses = {
    armor = 15,
    defense = 39,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 10000,
        speed = 85,
        speed_variation = 5,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 5,
        min = 90,
        max = 120,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = true,
    life_drain = true,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "You desecrated this temple!", yell = false },
    { text = "Noone will stop my ascension!", yell = false },
    { text = "My powers are divine!", yell = false },
    { text = "Muahahaha!", yell = false },
  },
  summons = {
    max = 2,
    { name = "Demon Skeleton", delay = 18, max = 2 },
  },
  loot = {
    { id = 3037, chance = 400 }, -- yellow gem
    { id = 3289, chance = 11000 }, -- staff
    { id = 3738, chance = 7000 }, -- sling herb
    { id = 2815, chance = 30000 }, -- scroll
    { id = 3551, chance = 9000 }, -- sandals
    { id = 3593, chance = 20000 }, -- melon
    { id = 3061, chance = 1500 }, -- life crystal
    { id = 3509, chance = 9000 }, -- inkwell
    { id = 3563, chance = 9000 }, -- green tunic
    { id = 3661, chance = 9000 }, -- grave flower
    { id = 3082, chance = 2000 }, -- elven amulet
    { id = 2917, chance = 9000 }, -- candlestick
    { id = 3600, chance = 14000 }, -- bread
    { id = 2902, chance = 6500 }, -- bowl
    { id = 3147, chance = 18000 }, -- blank rune
    { id = 5805, chance = 6500 }, -- golden goblet
    { id = 5922, chance = 100000 }, -- holy orchid
  },
}
