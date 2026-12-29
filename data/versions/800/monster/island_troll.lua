-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/island troll.xml.
return {
  schema = 1,
  name = "island troll",
  description = "an island troll",
  race = "blood",
  experience = 20,
  speed = 23,
  mana_cost = 290,
  health = 50,
  max_health = 50,
  outfit = {
    look_type = 15,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 5960,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = false,
    pushable = true,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 15,
  },
  attacks = {
    {
      name = "melee",
      skill = 10,
      attack = 10,
    },
  },
  defenses = {
    armor = 7,
    defense = 9,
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
    { text = "Hmmm, turtles", yell = false },
    { text = "Hmmm, dogs", yell = false },
    { text = "Hmmm, wormds", yell = false },
    { text = "Groar", yell = false },
    { text = "Gruntz!", yell = false },
  },
  loot = {
    { id = 3336, chance = 4400 }, -- studded club
    { id = 3003, chance = 8100 }, -- rope
    { id = 3031, chance = 34000, count_max = 10 }, -- gold coin
    { id = 5096, chance = 5100 }, -- mango
    { id = 5901, chance = 30700 }, -- wood
    { id = 3268, chance = 20000 }, -- hand axe
    { id = 3355, chance = 9700 }, -- leather helmet
    { id = 3277, chance = 21000 }, -- spear
    { id = 3412, chance = 16600 }, -- wooden shield
    { id = 3552, chance = 11300 }, -- leather boots
  },
}
