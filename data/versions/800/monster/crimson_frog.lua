-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/crimson frog.xml.
return {
  schema = 1,
  name = "crimson frog",
  description = "a crimson frog",
  race = "blood",
  experience = 20,
  speed = 95,
  mana_cost = 305,
  health = 60,
  max_health = 60,
  outfit = {
    look_type = 226,
    look_head = 94,
    look_body = 78,
    look_legs = 94,
    look_feet = 78,
    corpse = 6079,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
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
      skill = 10,
      attack = 25,
    },
  },
  defenses = {
    armor = 8,
    defense = 8,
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
    { text = "Ribbit!", yell = false },
  },
  loot = {
    { id = 3031, chance = 25300, count_max = 7 }, -- gold coin
    { id = 3492, chance = 30900 }, -- worm
  },
}
