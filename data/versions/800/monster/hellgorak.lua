-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/hellgorak.xml.
return {
  schema = 1,
  name = "Hellgorak",
  description = "Hellgorak",
  race = "blood",
  experience = 10000,
  speed = 105,
  mana_cost = 0,
  health = 25850,
  max_health = 25850,
  outfit = {
    look_type = 12,
    look_head = 19,
    look_body = 96,
    look_legs = 21,
    look_feet = 81,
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
      skill = 130,
      attack = 130,
    },
    {
      name = "energy",
      delay = 11,
      min = -250,
      max = -850,
      length = 8,
      spread = 0,
      effect = "energy",
    },
    {
      name = "fire",
      delay = 11,
      min = -50,
      max = -600,
      radius = 5,
      target = true,
      effect = "firearea",
    },
    {
      name = "energy",
      delay = 25,
      min = -200,
      max = -400,
      range = 7,
      target = true,
      shoot = "energy",
    },
    {
      name = "manadrain",
      delay = 14,
      min = -200,
      max = -400,
      radius = 5,
      target = false,
      effect = "stun",
    },
  },
  defenses = {
    armor = 70,
    defense = 65,
    spells = {
      {
        name = "healing",
        delay = 11,
        min = 400,
        max = 1700,
        effect = "greenshimmer",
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
    physical = 2,
    energy = 2,
    earth = 2,
    fire = 2,
    drown = 305,
  },
  voices = {
    { text = "I'll sacrifice yours souls to seven!", yell = false },
    { text = "I'm bad news for you mortals!", yell = false },
    { text = "No man can defeat me!", yell = false },
    { text = "Your puny skills are no match for me.", yell = false },
    { text = "I smell your fear.", yell = false },
    { text = "Delicious!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 198 }, -- gold coin
    { id = 3344, chance = 29000 }, -- beastslayer axe
    { id = 3035, chance = 21000, count_max = 30 }, -- platinum coin
    { id = 3381, chance = 19000 }, -- crown armor
    { id = 3027, chance = 14400, count_max = 25 }, -- black pearl
    { id = 3008, chance = 13400 }, -- crystal necklace
    { id = 3030, chance = 13300, count_max = 25 }, -- small ruby
    { id = 3026, chance = 13200, count_max = 25 }, -- white pearl
    { id = 7456, chance = 12400 }, -- noble axe
    { id = 3028, chance = 12300, count_max = 25 }, -- small diamond
    { id = 3029, chance = 11900, count_max = 25 }, -- small sapphire
    { id = 3016, chance = 11800 }, -- ruby necklace
    { id = 3033, chance = 11500, count_max = 25 }, -- small amethyst
    { id = 3032, chance = 11300, count_max = 25 }, -- small emerald
    { id = 3554, chance = 10000 }, -- steel boots
    { id = 3382, chance = 9700 }, -- crown legs
    { id = 5954, chance = 9700, count_max = 2 }, -- demon horn
    { id = 3013, chance = 9600 }, -- golden amulet
    { id = 3371, chance = 9600 }, -- knight legs
    { id = 3081, chance = 8300 }, -- stone skin amulet
    { id = 3567, chance = 8000 }, -- blue robe
    { id = 7412, chance = 3000 }, -- butcher's axe
    { id = 3360, chance = 2600 }, -- golden armor
    { id = 7388, chance = 1700 }, -- vile axe
    { id = 7453, chance = 600 }, -- executioner
    { id = 3364, chance = 300 }, -- golden legs
  },
}
