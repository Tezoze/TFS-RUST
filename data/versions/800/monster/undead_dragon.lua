-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/undead dragon.xml.
return {
  schema = 1,
  name = "undead dragon",
  description = "an undead dragon",
  race = "undead",
  experience = 7200,
  speed = 125,
  mana_cost = 0,
  health = 8350,
  max_health = 8350,
  outfit = {
    look_type = 231,
    corpse = 6305,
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
    run_health = 300,
  },
  attacks = {
    {
      name = "melee",
      skill = 90,
      attack = 96,
    },
    {
      name = "physical",
      delay = 5,
      min = -300,
      max = -400,
      range = 7,
      radius = 4,
      target = true,
      effect = "redspark",
    },
    {
      name = "physical",
      delay = 10,
      min = -125,
      max = -600,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "poison",
      delay = 5,
      min = -100,
      max = -390,
      range = 7,
      radius = 4,
      target = true,
      shoot = "poison",
      effect = "poison",
    },
    {
      name = "poison",
      delay = 15,
      min = 0,
      max = -180,
      range = 7,
      target = true,
      shoot = "poison",
      effect = "poison",
    },
    {
      name = "poison",
      delay = 10,
      min = -150,
      max = -690,
      length = 8,
      spread = 3,
      effect = "poison",
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -300,
      max = -700,
      length = 8,
      spread = 3,
      effect = "redshimmer",
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -100,
      max = -200,
      radius = 3,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 40,
    defense = 40,
    spells = {
      {
        name = "healing",
        delay = 15,
        min = 200,
        max = 250,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "FEEEED MY ETERNAL HUNGER!", yell = true },
    { text = "I SENSE LIFE", yell = true },
  },
  loot = {
    { id = 3031, chance = 35500, count_max = 100 }, -- gold coin
    { id = 3031, chance = 55500, count_max = 98 }, -- gold coin
    { id = 3035, chance = 52000, count_max = 5 }, -- platinum coin
    { id = 6299, chance = 1100 }, -- death ring
    { id = 2903, chance = 6000 }, -- golden mug
    { id = 3450, chance = 15100, count_max = 15 }, -- power bolt
    { id = 3370, chance = 5500 }, -- knight armor
    { id = 3061, chance = 2500 }, -- life crystal
    { id = 5925, chance = 14100 }, -- hardened bone
    { id = 3392, chance = 1700 }, -- royal helmet
    { id = 3342, chance = 1200 }, -- war axe
    { id = 3029, chance = 28300, count_max = 2 }, -- small sapphire
    { id = 3027, chance = 22700, count_max = 2 }, -- black pearl
    { id = 3360, chance = 800 }, -- golden armor
  },
}
