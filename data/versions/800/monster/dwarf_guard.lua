-- data/monster/dwarf_guard.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "dwarf guard",
  description = "a dwarf guard",
  race = "blood",
  experience = 165,
  carry_strength = 800,
  speed = 63,
  mana_cost = 650,
  health = 245,
  max_health = 245,
  outfit = {
    look_type = 70,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4164,
  },
  change_target = { chance = 5 },
  target_strategy = { nearest = 70, weakest = 0, most_damage = 20, random = 10 },
  lose_target = { chance = 5 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 55,
      attack = 39,
      skill_factor = 1500,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 15,
    defense = 37,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Hail Durin!", yell = false },
  },
  loot = {
    { id = 3723, chance = 55000, count_max = 2 }, -- white mushroom
    { id = 3351, chance = 2000 }, -- steel helmet
    { id = 3033, chance = 100 }, -- small amethyst
    { id = 3377, chance = 10000 }, -- scale armor
    { id = 3552, chance = 40000 }, -- leather boots
    { id = 3031, chance = 50000, count_max = 30 }, -- gold coin
    { id = 3275, chance = 600 }, -- double axe
    { id = 3413, chance = 7500 }, -- battle shield
    { id = 3305, chance = 4000 }, -- battle hammer
    { id = 3092, chance = 200 }, -- axe ring
    { id = 5880, chance = 800 }, -- iron ore
  },
}
