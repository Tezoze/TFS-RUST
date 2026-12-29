-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/carrion worm.xml.
return {
  schema = 1,
  name = "carrion worm",
  description = "a carrion worm",
  race = "blood",
  experience = 70,
  speed = 25,
  mana_cost = 380,
  health = 145,
  max_health = 145,
  outfit = {
    look_type = 192,
    corpse = 6069,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 20,
      attack = 30,
    },
  },
  defenses = {
    armor = 8,
    defense = 11,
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
    { id = 3031, chance = 18700, count_max = 45 }, -- gold coin
    { id = 3492, chance = 2200, count_max = 2 }, -- worm
    { id = 3577, chance = 10000 }, -- meat
  },
}
