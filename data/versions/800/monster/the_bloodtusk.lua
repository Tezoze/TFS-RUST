-- 8.0 creature: data/versions/860/monster/the_bloodtusk.lua without the loot that is newer than 8.0.
return {
  schema = 1,
  name = "The Bloodtusk",
  description = "the Bloodtusk",
  race = "blood",
  experience = 300,
  speed = 55,
  mana_cost = 0,
  health = 600,
  max_health = 600,
  outfit = {
    look_type = 199,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6074,
  },
  change_target = { chance = 8 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 8 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 55,
      attack = 37,
    },
  },
  defenses = {
    armor = 40,
    defense = 57,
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
  elements = {
    earth = 85,
    fire = 110,
    ice = 110,
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 99 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 5 }, -- platinum coin
    { id = 7432, chance = 63000 }, -- furry club
    { id = 5911, chance = 60000 }, -- red piece of cloth
    { id = 3443, chance = 55000 }, -- tusk shield
    { id = 3044, chance = 41000, count_max = 4 }, -- elephant tusk
    { id = 7463, chance = 18000 }, -- mammoth fur cape
  },
}
