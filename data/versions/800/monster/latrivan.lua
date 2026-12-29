-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/latrivan.xml.
return {
  schema = 1,
  name = "Latrivan",
  description = "Latrivan",
  race = "fire",
  experience = 10000,
  speed = 97,
  mana_cost = 0,
  health = 25000,
  max_health = 25000,
  outfit = {
    look_type = 12,
    look_head = 120,
    look_body = 128,
    look_legs = 121,
    look_feet = 111,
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
      skill = 1,
      attack = 1,
    },
    {
      name = "fire",
      delay = 10,
      min = 0,
      max = -850,
      length = 8,
      spread = 3,
      effect = "firearea",
    },
    {
      name = "fire",
      delay = 10,
      min = -50,
      max = -250,
      length = 7,
      spread = 0,
      effect = "explosion",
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
      delay = 15,
      min = -60,
      max = -200,
      range = 7,
      radius = 4,
      target = false,
      shoot = "fire",
      effect = "firearea",
    },
  },
  defenses = {
    armor = 35,
    defense = 45,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  elements = {
    energy = 99,
  },
  voices = {
    { text = "I might reward you for killing my brother ~ with a swift death!", yell = true },
    { text = "Colateral damage is so fun!", yell = false },
    { text = "Golgordan you fool!", yell = false },
    { text = "We are the brothers of fear!", yell = false },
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
