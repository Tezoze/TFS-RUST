-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/fury.xml.
return {
  schema = 1,
  name = "fury",
  description = "a fury",
  race = "blood",
  experience = 4500,
  speed = 125,
  mana_cost = 0,
  health = 4100,
  max_health = 4100,
  outfit = {
    look_type = 149,
    look_head = 94,
    look_body = 77,
    look_legs = 96,
    look_feet = 0,
    look_addons = 3,
    corpse = 6081,
  },
  change_target = { chance = 10, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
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
      skill = 50,
      attack = 170,
    },
    {
      name = "fire",
      delay = 10,
      min = -200,
      max = -300,
      length = 8,
      spread = 3,
      effect = "explosionarea",
    },
    {
      name = "physical",
      delay = 5,
      min = -120,
      max = -700,
      length = 8,
      spread = 0,
      effect = "redspark",
    },
    {
      name = "physical",
      delay = 10,
      min = -120,
      max = -300,
      radius = 4,
      target = false,
      effect = "redspark",
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -120,
      max = -300,
      radius = 3,
      target = false,
      effect = "blackspark",
    },
    {
      name = "physical",
      delay = 10,
      min = -125,
      max = -250,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "speed",
      delay = 15,
      range = 7,
      duration = 30000,
      speed = -100,
      shoot = "death",
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 60,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Ahhhhrrrr!", yell = false },
    { text = "Waaaaah!", yell = false },
    { text = "Carnage!", yell = false },
    { text = "Dieee!", yell = false },
  },
  loot = {
    { id = 3031, chance = 30000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 30000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 38000, count_max = 69 }, -- gold coin
    { id = 3035, chance = 2800, count_max = 4 }, -- platinum coin
    { id = 6558, chance = 35000, count_max = 3 }, -- concentrated demonic blood
    { id = 3364, chance = 100 }, -- golden legs
    { id = 3577, chance = 25000 }, -- meat
    { id = 5021, chance = 1500, count_max = 4 }, -- orichalcum pearl
    { id = 5911, chance = 4000 }, -- red piece of cloth
    { id = 3003, chance = 8000, count_max = 3 }, -- rope
    { id = 5944, chance = 21500 }, -- soul orb
    { id = 3554, chance = 700 }, -- steel boots
    { id = 3065, chance = 20000 }, -- quagmire rod
    { id = 5944, chance = 5000 }, -- soul orb
    { id = 3007, chance = 400 }, -- crystal ring
    { id = 6299, chance = 300 }, -- death ring
    { id = 7456, chance = 3500 }, -- noble axe
  },
}
