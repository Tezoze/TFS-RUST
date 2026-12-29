-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/barbarian headsplitter.xml.
return {
  schema = 1,
  name = "barbarian headsplitter",
  description = "a barbarian headsplitter",
  race = "blood",
  experience = 85,
  speed = 57,
  mana_cost = 450,
  health = 100,
  max_health = 100,
  outfit = {
    look_type = 253,
    look_head = 115,
    look_body = 105,
    look_legs = 119,
    look_feet = 132,
    corpse = 6080,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 40,
      attack = 20,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -60,
      range = 7,
      radius = 1,
      target = true,
      shoot = "whirlwindaxe",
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
    paralyze = true,
    invisible = false,
  },
  elements = {
    energy = 80,
    earth = 110,
  },
  voices = {
    { text = "I will regain my honor with your blood!", yell = false },
    { text = "Surrender is not option!", yell = false },
    { text = "Its you or me!", yell = false },
    { text = "Die! Die! Die!", yell = false },
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 30 }, -- gold coin
    { id = 2920, chance = 61500 }, -- torch
    { id = 3291, chance = 15500 }, -- knife
    { id = 3354, chance = 20300 }, -- brass helmet
    { id = 3377, chance = 4000 }, -- scale armor
    { id = 3367, chance = 5000 }, -- viking helmet
    { id = 3114, chance = 3200 }, -- skull
    { id = 5913, chance = 900 }, -- brown piece of cloth
    { id = 3052, chance = 200 }, -- life ring
    { id = 7461, chance = 100 }, -- krimhorn helmet
    { id = 7457, chance = 100 }, -- fur boots
  },
}
