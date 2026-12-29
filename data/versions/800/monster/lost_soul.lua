-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/lost soul.xml.
return {
  schema = 1,
  name = "lost soul",
  description = "a lost soul",
  race = "undead",
  experience = 4000,
  speed = 110,
  mana_cost = 0,
  health = 5800,
  max_health = 5800,
  outfit = {
    look_type = 232,
    corpse = 6310,
  },
  change_target = { chance = 10, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 450,
  },
  attacks = {
    {
      name = "melee",
      skill = 80,
      attack = 90,
    },
    {
      name = "physical",
      delay = 10,
      min = -40,
      max = -210,
      length = 3,
      spread = 0,
      target = false,
      effect = "redshimmer",
    },
    {
      name = "speed",
      delay = 20,
      radius = 6,
      duration = 4000,
      speed = -100,
      target = false,
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 30,
    defense = 30,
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
  voices = {
    { text = "Forgive Meeeee!", yell = false },
    { text = "Mouuuurn meeee!", yell = false },
    { text = "Help meeee!", yell = false },
  },
  loot = {
    { id = 3031, chance = 99900, count_max = 198 }, -- gold coin
    { id = 3035, chance = 99900, count_max = 7 }, -- platinum coin
    { id = 3147, chance = 35200, count_max = 3 }, -- blank rune
    { id = 5944, chance = 15000 }, -- soul orb
    { id = 3027, chance = 12000, count_max = 3 }, -- black pearl
    { id = 3026, chance = 11000, count_max = 3 }, -- white pearl
    { id = 5806, chance = 5200 }, -- silver goblet
    { id = 3081, chance = 2900 }, -- stone skin amulet
    { id = 6299, chance = 2500 }, -- death ring
    { id = 3039, chance = 1900 }, -- red gem
    { id = 3016, chance = 1500 }, -- ruby necklace
    { id = 6525, chance = 1100 }, -- skeleton decoration
    { id = 3324, chance = 900 }, -- skull staff
    { id = 3428, chance = 800 }, -- tower shield
    { id = 5741, chance = 100 }, -- skull helmet
    { id = 7413, chance = 1900 }, -- titan axe
  },
}
