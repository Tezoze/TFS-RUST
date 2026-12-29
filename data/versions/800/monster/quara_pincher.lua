-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara pincher.xml.
return {
  schema = 1,
  name = "quara pincher",
  description = "a quara pincher",
  race = "blood",
  experience = 1200,
  speed = 135,
  mana_cost = 0,
  health = 1800,
  max_health = 1800,
  outfit = {
    look_type = 77,
    corpse = 6063,
  },
  change_target = { chance = 20, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 75,
      attack = 80,
    },
    {
      name = "speed",
      delay = 12,
      range = 1,
      duration = 3000,
      speed = -100,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 18,
    defense = 25,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Clank clank!", yell = false },
    { text = "Clap!", yell = false },
    { text = "Crrrk! Crrrk!", yell = false },
  },
  loot = {
    { id = 3031, chance = 19600, count_max = 100 }, -- gold coin
    { id = 3031, chance = 19600, count_max = 28 }, -- gold coin
    { id = 3286, chance = 10500 }, -- mace
    { id = 3269, chance = 20600 }, -- halberd
    { id = 3581, chance = 5400 }, -- shrimp
    { id = 3282, chance = 5400 }, -- morning star
    { id = 3369, chance = 1500 }, -- warrior helmet
    { id = 3030, chance = 5400 }, -- small ruby
    { id = 5895, chance = 2000 }, -- fish fin
    { id = 3381, chance = 800 }, -- crown armor
  },
}
