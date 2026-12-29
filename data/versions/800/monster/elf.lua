-- data/monster/elf.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "elf",
  description = "an elf",
  race = "blood",
  experience = 42,
  carry_strength = 500,
  speed = 55,
  mana_cost = 320,
  health = 100,
  max_health = 100,
  outfit = {
    look_type = 62,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4126,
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
      skill = 20,
      attack = 12,
      skill_factor = 1500,
      skill_next_level = 100,
      skill_add_count = 1,
    },
    {
      name = "physical",
      delay = 20,
      min = -15,
      max = -35,
      range = 7,
      shoot = "arrow",
    },
  },
  defenses = {
    armor = 6,
    defense = 12,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Ulathil beia Thratha!", yell = false },
    { text = "Bahaha aka!", yell = false },
    { text = "You are not welcome here.", yell = false },
    { text = "Flee as long as you can.", yell = false },
    { text = "Death to the defilers!", yell = false },
  },
  loot = {
    { id = 3376, chance = 15000 }, -- studded helmet
    { id = 3378, chance = 11000 }, -- studded armor
    { id = 3585, chance = 20000, count_max = 2 }, -- red apple
    { id = 3285, chance = 8000 }, -- longsword
    { id = 3552, chance = 11000 }, -- leather boots
    { id = 3411, chance = 13000 }, -- brass shield
    { id = 3447, chance = 7000, count_max = 3 }, -- arrow
    { id = 5921, chance = 1000 }, -- heaven blossom
  },
}
