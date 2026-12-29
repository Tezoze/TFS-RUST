-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/barbarian skullhunter.xml.
return {
  schema = 1,
  name = "barbarian skullhunter",
  description = "a barbarian skullhunter",
  race = "blood",
  experience = 85,
  speed = 62,
  mana_cost = 450,
  health = 135,
  max_health = 135,
  outfit = {
    look_type = 254,
    look_head = 0,
    look_body = 77,
    look_legs = 77,
    look_feet = 114,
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
      skill = 20,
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
    paralyze = true,
    invisible = false,
  },
  elements = {
    energy = 80,
    physical = 95,
    earth = 110,
  },
  voices = {
    { text = "You will become my trophy.", yell = false },
    { text = "Fight harder, coward.", yell = false },
    { text = "Show that you are a worthy opponent.", yell = false },
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 30 }, -- gold coin
    { id = 2920, chance = 60500 }, -- torch
    { id = 3354, chance = 19000 }, -- brass helmet
    { id = 3291, chance = 15200 }, -- knife
    { id = 3367, chance = 8000 }, -- viking helmet
    { id = 3377, chance = 3800 }, -- scale armor
    { id = 3114, chance = 3000 }, -- skull
    { id = 7449, chance = 200 }, -- crystal sword
    { id = 5913, chance = 500 }, -- brown piece of cloth
    { id = 3052, chance = 200 }, -- life ring
    { id = 7462, chance = 100 }, -- ragnir helmet
    { id = 7457, chance = 100 }, -- fur boots
  },
}
