-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/golgordan.xml.
return {
  schema = 1,
  name = "Golgordan",
  description = "Golgordan",
  race = "fire",
  experience = 10000,
  speed = 100,
  mana_cost = 0,
  health = 40000,
  max_health = 40000,
  outfit = {
    look_type = 12,
    look_head = 108,
    look_body = 100,
    look_legs = 105,
    look_feet = 114,
    corpse = 8721,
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
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 105,
      attack = 100,
    },
    {
      name = "fire",
      delay = 15,
      min = -60,
      max = -200,
      range = 7,
      radius = 4,
      shoot = "fire",
      effect = "firearea",
    },
    {
      name = "poisoncondition",
      delay = 11,
      min = -30,
      max = -30,
      length = 5,
      spread = 0,
      cycle = 70,
      effect = "poison",
    },
    {
      name = "physical",
      delay = 15,
      min = -50,
      max = -600,
      length = 8,
      spread = 3,
      effect = "mortarea",
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -600,
      range = 4,
      radius = 1,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "fire",
      delay = 10,
      min = 0,
      max = -600,
      length = 8,
      spread = 3,
      effect = "firearea",
    },
    {
      name = "physical",
      delay = 8,
      min = -50,
      max = -60,
      radius = 6,
      target = false,
      effect = "groundshaker",
    },
  },
  defenses = {
    armor = 48,
    defense = 54,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  elements = {
    physical = 99,
    fire = 101,
  },
  voices = {
    { text = "Latrivan, you fool!", yell = true },
    { text = "We are the right hand and the left hand of the seven!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 273 }, -- gold coin
    { id = 3275, chance = 30000 }, -- double axe
    { id = 6299, chance = 25000 }, -- death ring
    { id = 3098, chance = 25000 }, -- ring of healing
    { id = 3027, chance = 20000, count_max = 13 }, -- black pearl
    { id = 3032, chance = 20000, count_max = 10 }, -- small emerald
    { id = 3284, chance = 15000 }, -- ice rapier
    { id = 3046, chance = 15000 }, -- magic light wand
    { id = 3054, chance = 15000 }, -- silver amulet
    { id = 3029, chance = 15000, count_max = 10 }, -- small sapphire
    { id = 3026, chance = 15000, count_max = 13 }, -- white pearl
    { id = 3420, chance = 10000 }, -- demon shield
    { id = 6499, chance = 10000 }, -- demonic essence
    { id = 3051, chance = 10000 }, -- energy ring
    { id = 3281, chance = 10000 }, -- giant sword
    { id = 3063, chance = 10000 }, -- gold ring
    { id = 3364, chance = 10000 }, -- golden legs
    { id = 3041, chance = 5000 }, -- blue gem
    { id = 3356, chance = 5000 }, -- devil helmet
    { id = 3320, chance = 5000 }, -- fire axe
    { id = 3038, chance = 5000 }, -- green gem
    { id = 3048, chance = 5000 }, -- might ring
    { id = 3290, chance = 5000 }, -- silver dagger
    { id = 3033, chance = 15000, count_max = 12 }, -- small amethyst
    { id = 3066, chance = 5000 }, -- snakebite rod
    { id = 3049, chance = 5000 }, -- stealth ring
    { id = 3081, chance = 5000 }, -- stone skin amulet
  },
}
