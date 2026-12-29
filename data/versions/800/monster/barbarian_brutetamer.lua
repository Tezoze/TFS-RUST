-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/barbarian brutetamer.xml.
return {
  schema = 1,
  name = "barbarian brutetamer",
  description = "a barbarian brutetamer",
  race = "blood",
  experience = 90,
  speed = 54,
  mana_cost = 0,
  health = 145,
  max_health = 145,
  outfit = {
    look_type = 264,
    look_head = 78,
    look_body = 116,
    look_legs = 95,
    look_feet = 121,
    corpse = 6080,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    target_distance = 4,
    run_health = 10,
  },
  attacks = {
    {
      name = "melee",
      skill = 10,
      attack = 20,
    },
    {
      name = "physical",
      delay = 20,
      min = 0,
      max = -34,
      range = 7,
      radius = 1,
      target = true,
      shoot = "snowball",
    },
  },
  defenses = {
    armor = 10,
    defense = 10,
    spells = {
      {
        name = "healing",
        delay = 40,
        min = 50,
        max = 80,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  elements = {
    energy = 80,
    physical = 120,
  },
  voices = {
    { text = "To me, creatures of the wild!", yell = false },
    { text = "My instincts tell me about your cowardice.", yell = false },
  },
  summons = {
    max = 2,
    { name = "War Wolf", delay = 10 },
  },
  loot = {
    { id = 3031, chance = 58000, count_max = 15 }, -- gold coin
    { id = 3347, chance = 5200 }, -- hunting spear
    { id = 3597, chance = 11000, count_max = 2 }, -- corncob
    { id = 3358, chance = 8900 }, -- chain armor
    { id = 3289, chance = 6500 }, -- staff
    { id = 7343, chance = 7500 }, -- fur bag
    { id = 2824, chance = 5000 }, -- book
    { id = 268, chance = 600 }, -- grass
    { id = 7379, chance = 300 }, -- brutetamer's staff
    { id = 7457, chance = 100 }, -- fur boots
    { id = 7464, chance = 100 }, -- mammoth fur shorts
    { id = 7463, chance = 100 }, -- mammoth fur cape
  },
}
