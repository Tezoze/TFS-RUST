-- data/monster/dwarf.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "dwarf",
  description = "a dwarf",
  race = "blood",
  experience = 45,
  carry_strength = 800,
  speed = 45,
  mana_cost = 320,
  health = 90,
  max_health = 90,
  outfit = {
    look_type = 69,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4141,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = true,
    convinceable = true,
    can_push_items = false,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 23,
      attack = 14,
      skill_factor = 1500,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 8,
    defense = 14,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = false,
  },
  voices = {
    { text = "Hail Durin!", yell = false },
  },
  loot = {
    { id = 3723, chance = 50000 }, -- white mushroom
    { id = 3378, chance = 8000 }, -- studded armor
    { id = 3456, chance = 10000 }, -- pick
    { id = 3505, chance = 8000 }, -- letter
    { id = 3559, chance = 10000 }, -- leather legs
    { id = 3276, chance = 25000 }, -- hatchet
    { id = 3031, chance = 45000, count_max = 8 }, -- gold coin
    { id = 3097, chance = 100 }, -- dwarven ring
    { id = 3430, chance = 10000 }, -- copper shield
    { id = 3274, chance = 15000 }, -- axe
    { id = 5880, chance = 700 }, -- iron ore
  },
}
