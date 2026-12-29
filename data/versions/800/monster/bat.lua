-- data/monster/bat.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "bat",
  description = "a bat",
  race = "blood",
  experience = 10,
  carry_strength = 100,
  speed = 60,
  mana_cost = 250,
  health = 30,
  max_health = 30,
  outfit = {
    look_type = 122,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4363,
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
    run_health = 3,
  },
  attacks = {
    {
      name = "melee",
      skill = 16,
      attack = 8,
      skill_factor = 1200,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 1,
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
    { text = "Flap! Flap!", yell = false },
  },
  loot = {
    { id = 5894, chance = 800 }, -- bat wing
  },
}
