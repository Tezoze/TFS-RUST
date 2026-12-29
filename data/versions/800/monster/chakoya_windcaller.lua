-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/chakoya windcaller.xml.
return {
  schema = 1,
  name = "chakoya windcaller",
  description = "a chakoya windcaller",
  race = "blood",
  experience = 48,
  speed = 57,
  mana_cost = 305,
  health = 84,
  max_health = 84,
  outfit = {
    look_type = 260,
    corpse = 7320,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    target_distance = 4,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 12,
      attack = 20,
    },
    {
      name = "physical",
      delay = 15,
      min = -16,
      max = -32,
      range = 7,
      shoot = "snowball",
    },
    {
      name = "physical",
      delay = 10,
      min = -9,
      max = -30,
      length = 5,
      spread = 2,
      target = false,
      effect = "poff",
    },
  },
  defenses = {
    armor = 10,
    defense = 10,
    spells = {
      {
        name = "invisible",
        delay = 15,
        duration = 3000,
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
    invisible = false,
  },
  elements = {
    fire = 50,
    energy = 115,
  },
  voices = {
    { text = "Mupi! Si siyoqua jinuma!", yell = false },
    { text = "Siqsiq ji jusipa!", yell = false },
    { text = "Jagura taluka taqua!", yell = false },
    { text = "Quatu nguraka!", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 26 }, -- gold coin
    { id = 3578, chance = 29000, count_max = 3 }, -- fish
    { id = 3441, chance = 900 }, -- bone shield
    { id = 7159, chance = 100 }, -- green perch
    { id = 7158, chance = 100 }, -- rainbow trout
    { id = 3580, chance = 100 }, -- fish
    { id = 3354, chance = 3200 }, -- brass helmet
  },
}
