-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/madareth.xml.
return {
  schema = 1,
  name = "Madareth",
  description = "Madareth",
  race = "fire",
  experience = 10000,
  speed = 108,
  mana_cost = 0,
  health = 75000,
  max_health = 75000,
  outfit = {
    look_type = 12,
    look_head = 77,
    look_body = 116,
    look_legs = 82,
    look_feet = 79,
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
    run_health = 1200,
  },
  attacks = {
    {
      name = "melee",
      skill = 120,
      attack = 135,
    },
    {
      name = "energy",
      delay = 15,
      min = -180,
      max = -660,
      radius = 4,
      target = true,
      effect = "energy",
    },
    {
      name = "physical",
      delay = 10,
      min = -600,
      max = -850,
      length = 5,
      spread = 2,
      effect = "poff",
    },
    {
      name = "manadrain",
      delay = 20,
      min = 0,
      max = -200,
      radius = 4,
      target = true,
      effect = "redshimmer",
    },
    {
      name = "manadrain",
      delay = 5,
      min = 0,
      max = -250,
      radius = 5,
      target = true,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 48,
    defense = 46,
    spells = {
      {
        name = "healing",
        delay = 14,
        min = 400,
        max = 900,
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
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  elements = {
    fire = 105,
    energy = 1,
  },
  voices = {
    { text = "I am going to play with yourself!", yell = true },
    { text = "Feel my wrath!", yell = false },
    { text = "No one matches my battle prowess!", yell = false },
    { text = "You will all die!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 150 }, -- gold coin
    { id = 7443, chance = 33000 }, -- bullseye potion
    { id = 7440, chance = 28000 }, -- mastermind potion
    { id = 7439, chance = 23000 }, -- berserk potion
    { id = 6299, chance = 19000 }, -- death ring
    { id = 3067, chance = 19000 }, -- tempest rod
    { id = 3035, chance = 19000, count_max = 26 }, -- platinum coin
    { id = 3265, chance = 19000 }, -- two handed sword
    { id = 7404, chance = 16000 }, -- assassin dagger
    { id = 3092, chance = 16000 }, -- axe ring
    { id = 3093, chance = 14000 }, -- club ring
    { id = 6499, chance = 14000 }, -- demonic essence
    { id = 7407, chance = 14000 }, -- haunted blade
    { id = 2949, chance = 14000 }, -- lyre
    { id = 7418, chance = 14000 }, -- nightmare blade
    { id = 2966, chance = 14000 }, -- war drum
    { id = 3071, chance = 11000 }, -- wand of inferno
    { id = 7416, chance = 9500 }, -- bloody edge
    { id = 7449, chance = 200 }, -- crystal sword
    { id = 3098, chance = 9500 }, -- ring of healing
    { id = 5954, chance = 7000, count_max = 2 }, -- demon horn
    { id = 3052, chance = 7000 }, -- life ring
    { id = 7383, chance = 7000 }, -- relic sword
    { id = 3053, chance = 7000 }, -- time ring
    { id = 2958, chance = 7000 }, -- war horn
    { id = 2965, chance = 4700 }, -- didgeridoo
    { id = 3097, chance = 4700 }, -- dwarven ring
    { id = 3284, chance = 4700 }, -- ice rapier
    { id = 7386, chance = 4700 }, -- mercenary sword
    { id = 3091, chance = 4700 }, -- sword ring
  },
}
