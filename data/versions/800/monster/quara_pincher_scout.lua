-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara pincher scout.xml.
return {
  schema = 1,
  name = "quara pincher scout",
  description = "a quara pincher scout",
  race = "blood",
  experience = 600,
  speed = 62,
  mana_cost = 0,
  health = 775,
  max_health = 775,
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
      skill = 50,
      attack = 80,
    },
    {
      name = "speed",
      delay = 10,
      range = 1,
      duration = 3000,
      speed = -100,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 30,
    defense = 35,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = true,
    physical = false,
    outfit = true,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Clank clank!", yell = false },
    { text = "Clap!", yell = false },
  },
  loot = {
    { id = 3031, chance = 26000, count_max = 50 }, -- gold coin
    { id = 3357, chance = 7300 }, -- plate armor
    { id = 3282, chance = 1300 }, -- morning star
    { id = 3030, chance = 3000 }, -- small ruby
    { id = 3269, chance = 4400 }, -- halberd
    { id = 3286, chance = 9600 }, -- mace
    { id = 3061, chance = 1000 }, -- life crystal
    { id = 5895, chance = 1000 }, -- fish fin
  },
}
