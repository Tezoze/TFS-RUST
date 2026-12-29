-- data/monster/bear.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "bear",
  description = "a bear",
  race = "blood",
  experience = 23,
  carry_strength = 300,
  speed = 38,
  mana_cost = 300,
  health = 80,
  max_health = 80,
  outfit = {
    look_type = 16,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4030,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = false,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 15,
  },
  attacks = {
    {
      name = "melee",
      skill = 15,
      attack = 17,
      skill_factor = 2000,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 6,
    defense = 6,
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
  voices = {
    { text = "Grrrr", yell = false },
    { text = "Groar", yell = false },
  },
  loot = {
    { id = 3492, chance = 5000 }, -- worm
    { id = 3577, chance = 70000, count_max = 4 }, -- meat
    { id = 3582, chance = 40000, count_max = 2 }, -- ham
    { id = 5896, chance = 2500 }, -- bear paw
    { id = 5902, chance = 1000 }, -- honeycomb
  },
}
