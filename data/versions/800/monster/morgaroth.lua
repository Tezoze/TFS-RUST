-- data/monster/morgaroth.lua with the loot of 7.8 to 8.0 (last lines), by tools/sabrehaven-800/convert_loot.py.
return {
  schema = 1,
  name = "Morgaroth",
  description = "Morgaroth",
  race = "fire",
  experience = 15000,
  carry_strength = 5000,
  speed = 185,
  mana_cost = 0,
  health = 55000,
  max_health = 55000,
  outfit = {
    look_type = 35,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4097,
  },
  change_target = { chance = 10 },
  target_strategy = { nearest = 65, weakest = 5, most_damage = 15, random = 15 },
  lose_target = { chance = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 2500,
  },
  attacks = {
    {
      name = "strength",
      delay = 14,
      radius = 5,
      target = false,
      skills = 2,
      percent = -70,
      variation = 20,
      duration = 7000,
      effect = "blackspark",
    },
    {
      name = "strength",
      delay = 12,
      range = 7,
      skills = 5,
      percent = -85,
      variation = 15,
      duration = 3000,
      shoot = "largerock",
      effect = "teleport",
    },
    {
      name = "melee",
      skill = 200,
      attack = 200,
      skill_factor = 1000,
      skill_next_level = 50,
      skill_add_count = 5,
    },
    {
      name = "lifedrain",
      delay = 7,
      min = -500,
      max = -850,
      length = 8,
      spread = 0,
      effect = "redshimmer",
    },
    {
      name = "fire",
      delay = 3,
      min = -100,
      max = -900,
      range = 7,
      radius = 7,
      target = true,
      shoot = "fire",
      effect = "firearea",
    },
    {
      name = "speed",
      delay = 8,
      radius = 8,
      duration = 30000,
      speed = -90,
      speed_variation = 10,
      target = false,
      effect = "rednote",
    },
    {
      name = "manadrain",
      delay = 10,
      min = -400,
      max = -700,
      radius = 8,
      target = false,
      effect = "greenshimmer",
    },
    {
      name = "lifedrain",
      delay = 8,
      min = -400,
      max = -700,
      radius = 8,
      target = false,
      effect = "bluebubble",
    },
    {
      name = "manadrain",
      delay = 16,
      min = -100,
      max = -1000,
      range = 7,
      shoot = "energy",
      effect = "poff",
    },
  },
  defenses = {
    armor = 130,
    defense = 130,
    spells = {
      {
        name = "speed",
        delay = 18,
        duration = 7000,
        speed = 95,
        speed_variation = 5,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 4,
        min = 800,
        max = 1200,
        effect = "blueshimmer",
      },
      {
        name = "healing",
        delay = 7,
        min = 3000,
        max = 6000,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = true,
    poison = true,
    physical = false,
    outfit = true,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "I AM MORGAROTH, LORD OF THE TRIANGLE ... AND YOU ARE LOST!", yell = true },
    { text = "THE TRIANGLE OF TERROR WILL RISE!", yell = true },
    { text = "MY SEED IS FEAR AND MY HARVEST ARE YOUR SOULS!", yell = true },
    { text = "ZATHROTH! LOOK AT THE DESTRUCTION I AM CAUSING IN YOUR NAME!", yell = true },
  },
  summons = {
    max = 6,
    { name = "Demon", delay = 8, max = 6 },
  },
  loot = {
    { id = 3026, chance = 12500, count_max = 15 }, -- white pearl
    { id = 3069, chance = 3500 }, -- volcanic rod
    { id = 3002, chance = 100 }, -- voodoo doll
    { id = 3265, chance = 20000 }, -- two handed sword
    { id = 3309, chance = 13500 }, -- thunder hammer
    { id = 2993, chance = 14500 }, -- teddy bear
    { id = 3034, chance = 14000, count_max = 7 }, -- talon
    { id = 3058, chance = 2500 }, -- strange symbol
    { id = 3081, chance = 4000 }, -- stone skin amulet
    { id = 3049, chance = 9500 }, -- stealth ring
    { id = 3029, chance = 13500, count_max = 10 }, -- small sapphire
    { id = 3032, chance = 15500, count_max = 10 }, -- small emerald
    { id = 3028, chance = 9500, count_max = 5 }, -- small diamond
    { id = 3033, chance = 13500, count_max = 20 }, -- small amethyst
    { id = 3324, chance = 5000 }, -- skull staff
    { id = 3290, chance = 15500 }, -- silver dagger
    { id = 3054, chance = 13000 }, -- silver amulet
    { id = 3006, chance = 3500 }, -- ring of the sky
    { id = 3098, chance = 13000 }, -- ring of healing
    { id = 2848, chance = 2600 }, -- purple tome
    { id = 3084, chance = 4500 }, -- protection amulet
    { id = 3055, chance = 4500 }, -- platinum amulet
    { id = 3060, chance = 12000 }, -- orb
    { id = 3062, chance = 4000 }, -- mind stone
    { id = 3048, chance = 5000 }, -- might ring
    { id = 3414, chance = 7500 }, -- mastermind shield
    { id = 3366, chance = 3000 }, -- magic plate armor
    { id = 3046, chance = 11500 }, -- magic light wand
    { id = 3061, chance = 1000 }, -- life crystal
    { id = 3284, chance = 7500 }, -- ice rapier
    { id = 3072, chance = 2500 }, -- wand of plague
    { id = 3038, chance = 1500 }, -- green gem
    { id = 3066, chance = 3500 }, -- snakebite rod
    { id = 3306, chance = 4500 }, -- golden sickle
    { id = 2903, chance = 7500 }, -- golden mug
    { id = 3364, chance = 5000 }, -- golden legs
    { id = 3063, chance = 8000 }, -- gold ring
    { id = 3031, chance = 66600, count_max = 100 }, -- gold coin
    { id = 3031, chance = 77700, count_max = 100 }, -- gold coin
    { id = 3031, chance = 88800, count_max = 100 }, -- gold coin
    { id = 3031, chance = 99900, count_max = 100 }, -- gold coin
    { id = 3281, chance = 12500 }, -- giant sword
    { id = 3320, chance = 17000 }, -- fire axe
    { id = 3051, chance = 13500 }, -- energy ring
    { id = 3322, chance = 4500 }, -- dragon hammer
    { id = 3275, chance = 20000 }, -- double axe
    { id = 3356, chance = 11000 }, -- devil helmet
    { id = 3420, chance = 15500 }, -- demon shield
    { id = 3007, chance = 5500 }, -- crystal ring
    { id = 3008, chance = 1500 }, -- crystal necklace
    { id = 3076, chance = 2500 }, -- crystal ball
    { id = 3070, chance = 3500 }, -- moonlight rod
    { id = 3079, chance = 4000 }, -- boots of haste
    { id = 3041, chance = 1500 }, -- blue gem
    { id = 3027, chance = 15000, count_max = 15 }, -- black pearl
    { id = 3116, chance = 9000 }, -- big bone
    { id = 3025, chance = 3500 }, -- ancient amulet
    { id = 5943, chance = 1000 }, -- Morgaroth's heart
    { id = 5954, chance = 20000, count_max = 2 }, -- demon horn
  },
}
