-- 8.0 creature: data/versions/860/monster/demon_goblin.lua without the loot that is newer than 8.0.
return {
  schema = 1,
  name = "demon goblin",
  description = "a demon goblin",
  race = "blood",
  experience = 25,
  speed = 35,
  mana_cost = 0,
  health = 50,
  max_health = 50,
  outfit = {
    look_type = 35,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6002,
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
    run_health = 15,
  },
  attacks = {
    {
      name = "melee",
      skill = 13,
      attack = 9,
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -25,
      range = 7,
      shoot = "smallstone",
    },
  },
  defenses = {
    armor = 10,
    defense = 10,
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
    energy = 80,
    holy = 99,
    earth = 112,
    death = 110,
  },
  loot = {
    { id = 1781, chance = 15290, count_max = 3 }, -- small stone
    { id = 3031, chance = 50320, count_max = 9 }, -- gold coin
    { id = 3115, chance = 1130 }, -- bone
    { id = 3120, chance = 1000 }, -- moldy cheese
    { id = 3267, chance = 1800 }, -- dagger
    { id = 3294, chance = 8870 }, -- short sword
    { id = 3337, chance = 4900 }, -- bone club
    { id = 3355, chance = 1940 }, -- leather helmet
    { id = 3361, chance = 2510 }, -- leather armor
    { id = 3462, chance = 9700 }, -- small axe
    { id = 3578, chance = 12750 }, -- fish
  },
}
