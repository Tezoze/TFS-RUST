-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/penguin.xml.
return {
  schema = 1,
  name = "penguin",
  description = "penguin",
  race = "blood",
  experience = 1,
  speed = 51,
  mana_cost = 300,
  health = 33,
  max_health = 33,
  outfit = {
    look_type = 250,
    corpse = 7334,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = false,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 32,
  },
  attacks = {
    {
      name = "melee",
      skill = 10,
      attack = 3,
    },
  },
  defenses = {
    armor = 5,
    defense = 5,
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
    energy = 105,
  },
  loot = {
    { id = 3578, chance = 7500, count_max = 2 }, -- fish
    { id = 7159, chance = 100 }, -- green perch
    { id = 7158, chance = 100 }, -- rainbow trout
  },
}
