-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/ice golem.xml.
return {
  schema = 1,
  name = "ice golem",
  description = "an ice golem",
  race = "undead",
  experience = 295,
  speed = 55,
  mana_cost = 0,
  health = 385,
  max_health = 385,
  outfit = {
    look_type = 261,
    corpse = 7282,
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
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 100,
      attack = 40,
    },
    {
      name = "speed",
      delay = 13,
      length = 8,
      spread = 0,
      duration = 20000,
      speed = -95,
      effect = "energy",
    },
    {
      name = "physical",
      delay = 15,
      min = -50,
      max = -85,
      range = 7,
      shoot = "snowball",
      effect = "poff",
    },
  },
  defenses = {
    armor = 25,
    defense = 26,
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
  elements = {
    physical = 75,
    energy = 120,
  },
  voices = {
    { text = "Chrrr.", yell = false },
    { text = "Crrrrk.", yell = false },
    { text = "Gnarr.", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 3 }, -- gold coin
    { id = 7441, chance = 5000 }, -- ice cube
    { id = 3027, chance = 1600 }, -- black pearl
    { id = 3029, chance = 500 }, -- small sapphire
    { id = 3373, chance = 400 }, -- strange helmet
    { id = 236, chance = 400 }, -- sand
    { id = 3284, chance = 400 }, -- ice rapier
    { id = 7290, chance = 200 }, -- shard
    { id = 7449, chance = 100 }, -- crystal sword
    { id = 829, chance = 100 }, -- gravel
    { id = 3028, chance = 6600 }, -- small diamond
  },
}
