-- Generated from XML. Source: monsters/gargoyle.xml
return {
  schema = 1,
  name = "gargoyle",
  description = "a gargoyle",
  race = "undead",
  experience = 150,
  carry_strength = 600,
  speed = 60,
  mana_cost = 0,
  health = 250,
  max_health = 250,
  outfit = {
    look_type = 95,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4203,
  },
  change_target = { chance = 5 },
  target_strategy = { nearest = 70, weakest = 0, most_damage = 30, random = 0 },
  lose_target = { chance = 5 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 30,
  },
  attacks = {
    {
      name = "melee",
      skill = 45,
      attack = 24,
      skill_factor = 2000,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 26,
    defense = 30,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 5,
        max = 15,
        effect = "blueshimmer",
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
    paralyze = false,
    invisible = false,
  },
  voices = {
    { text = "Harrrr Harrrr!", yell = false },
    { text = "Stone sweet stone.", yell = false },
    { text = "Feel my claws, softskin.", yell = false },
    { text = "Chhhhhrrrrk!", yell = false },
    { text = "There is a stone in your shoe!", yell = false },
  },
  loot = {
    { id = 3012, chance = 200 }, -- wolf tooth chain
    { id = 3336, chance = 8000 }, -- studded club
    { id = 3351, chance = 200 }, -- steel helmet
    { id = 1781, chance = 10000, count_max = 10 }, -- small stone
    { id = 3282, chance = 1000 }, -- morning star
    { id = 3577, chance = 50000 }, -- meat
    { id = 3582, chance = 20000, count_max = 2 }, -- ham
    { id = 3031, chance = 40000, count_max = 20 }, -- gold coin
    { id = 3031, chance = 70000, count_max = 10 }, -- gold coin
    { id = 3383, chance = 200 }, -- dark armor
    { id = 3093, chance = 100 }, -- club ring
    { id = 3413, chance = 1500 }, -- battle shield
  },
}
