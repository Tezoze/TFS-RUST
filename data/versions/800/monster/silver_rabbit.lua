-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/silver rabbit.xml.
return {
  schema = 1,
  name = "silver rabbit",
  description = "a silver rabbit",
  race = "blood",
  experience = 0,
  speed = 55,
  mana_cost = 220,
  health = 15,
  max_health = 15,
  outfit = {
    look_type = 262,
    look_head = 69,
    look_body = 66,
    look_legs = 69,
    look_feet = 66,
    corpse = 7338,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = false,
    target_distance = 0,
    run_health = 15,
  },
  attacks = {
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
  loot = {
    { id = 3577, chance = 86100, count_max = 2 }, -- meat
    { id = 3595, chance = 11100 }, -- carrot
  },
}
