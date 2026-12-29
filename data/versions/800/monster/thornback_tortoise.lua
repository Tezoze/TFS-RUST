-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/thornback tortoise.xml.
return {
  schema = 1,
  name = "thornback tortoise",
  description = "a thornback tortoise",
  race = "blood",
  experience = 150,
  speed = 50,
  mana_cost = 490,
  health = 300,
  max_health = 300,
  outfit = {
    look_type = 198,
    corpse = 6073,
  },
  change_target = { chance = 0, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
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
      skill = 45,
      attack = 40,
    },
    {
      name = "poisoncondition",
      delay = 10,
      range = 5,
      cycle = 20,
      shoot = "poison",
    },
  },
  defenses = {
    armor = 18,
    defense = 18,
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
  loot = {
    { id = 3031, chance = 30400, count_max = 26 }, -- gold coin
    { id = 3578, chance = 12100 }, -- fish
    { id = 3723, chance = 1600 }, -- white mushroom
    { id = 5678, chance = 1000, count_max = 3 }, -- tortoise egg
    { id = 3279, chance = 1000 }, -- war hammer
  },
}
