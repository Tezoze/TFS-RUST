-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "The Plasmother",
  description = "The Plasmother",
  race = "venom",
  experience = 8300,
  speed = 115,
  mana_cost = 0,
  health = 8000,
  max_health = 8000,
  outfit = {
    look_type = 238,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6532,
  },
  change_target = { chance = 10 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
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
      skill = 30,
      attack = 50,
    },
    {
      name = "speed",
      delay = 6,
      speed = -95,
      duration = 10000,
      radius = 6,
      target = false,
      effect = "poison",
    },
    {
      name = "poison",
      delay = 7,
      min = -200,
      max = -350,
      radius = 4,
      target = false,
      effect = "poison",
    },
    {
      name = "poison",
      delay = 10,
      min = -200,
      max = -530,
      radius = 4,
      range = 7,
      target = true,
      shoot = "poison",
      effect = "greenspark",
    },
    {
      name = "physical",
      delay = 10,
      min = -300,
      max = -800,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 30,
    defense = 30,
    spells = {
      {
        name = "healing",
        delay = 1,
        min = 505,
        max = 605,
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
    { text = "Blubb" },
    { text = "Blubb Blubb" },
    { text = "Blubberdiblubb" },
  },
  summons = {
    max = 2,
    { name = "Defiler", delay = 10, max = 2 },
  },
  loot = {
    { id = 3031, chance = 20000, count_max = 177 }, -- gold coin
    { id = 3035, chance = 25000, count_max = 13 }, -- platinum coin
    { id = 6499, chance = 45000 }, -- demonic essence
    { id = 3027, chance = 5000, count_max = 3 }, -- black pearl
    { id = 3029, chance = 5000, count_max = 3 }, -- small sapphire
    { id = 5944, chance = 35000 }, -- soul orb
    { id = 6535, chance = 100000 }, -- Plasmother's remains
  },
}
