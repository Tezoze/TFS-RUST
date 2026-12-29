-- data/monster/chicken.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "chicken",
  description = "a chicken",
  race = "blood",
  experience = 0,
  carry_strength = 200,
  speed = 24,
  mana_cost = 220,
  health = 15,
  max_health = 15,
  outfit = {
    look_type = 111,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4330,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = false,
    summonable = true,
    illusionable = true,
    pushable = true,
    convinceable = true,
    can_push_items = false,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 15,
  },
  attacks = {
    {
      name = "melee",
      skill = 0,
      attack = 0,
      skill_factor = 1200,
      skill_next_level = 0,
      skill_add_count = 0,
    },
  },
  defenses = {
    armor = 1,
    defense = 2,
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
    { text = "Gokgoooook", yell = false },
    { text = "Cluck Cluck", yell = false },
  },
  loot = {
    { id = 3492, chance = 30000, count_max = 3 }, -- worm
    { id = 3577, chance = 2000, count_max = 2 }, -- meat
    { id = 3606, chance = 1000 }, -- egg
    { id = 5890, chance = 30000 }, -- chicken feather
  },
}
