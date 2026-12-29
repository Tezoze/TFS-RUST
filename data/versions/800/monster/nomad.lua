-- 8.0 creature: data/versions/860/monster/nomad.lua without the loot that is newer than 8.0.
return {
  schema = 1,
  name = "nomad",
  description = "a nomad",
  race = "blood",
  experience = 60,
  speed = 67,
  mana_cost = 420,
  health = 160,
  max_health = 160,
  outfit = {
    look_type = 146,
    look_head = 114,
    look_body = 20,
    look_legs = 22,
    look_feet = 2,
    look_addons = 2,
    corpse = 6080,
  },
  change_target = { chance = 8 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 8 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 18,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 40,
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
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
    fire = 80,
    holy = 90,
    physical = 112,
    ice = 110,
    death = 105,
  },
  voices = {
    { text = "We are the true sons of the desert!" },
    { text = "I will leave your remains to the vultures!" },
    { text = "We are swift as the wind of the desert!" },
  },
  loot = {
    { id = 3031, chance = 16250, count_max = 51 }, -- gold coin
    { id = 3577, chance = 22500, count_max = 2 }, -- meat
    { id = 3274, chance = 28000 }, -- axe
    { id = 3411, chance = 20000 }, -- brass shield
    { id = 3559, chance = 13750 }, -- leather legs
    { id = 3286, chance = 12500 }, -- mace
    { id = 3352, chance = 4500 }, -- chain helmet
    { id = 2853, chance = 1 }, -- bag
    { id = 3359, chance = 1500 }, -- brass armor
    { id = 3409, chance = 750 }, -- steel shield
    { id = 3353, chance = 450 }, -- iron helmet
    { id = 3307, chance = 3000 }, -- scimitar
  },
}
