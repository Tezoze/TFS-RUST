-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/ushuriel.xml.
return {
  schema = 1,
  name = "Ushuriel",
  description = "Ushuriel",
  race = "fire",
  experience = 10500,
  speed = 100,
  mana_cost = 0,
  health = 31500,
  max_health = 31500,
  outfit = {
    look_type = 12,
    look_head = 0,
    look_body = 95,
    look_legs = 19,
    look_feet = 112,
    corpse = 8721,
  },
  change_target = { chance = 10, interval = 1000 },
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
    run_health = 1500,
  },
  attacks = {
    {
      name = "melee",
      skill = 140,
      attack = 145,
    },
    {
      name = "physical",
      delay = 10,
      min = -250,
      max = -500,
      length = 10,
      spread = 0,
      effect = "mortarea",
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -400,
      length = 8,
      spread = 3,
      effect = "poff",
    },
    {
      name = "energycondition",
      delay = 15,
      min = -25,
      max = -25,
      radius = 4,
      cycle = 70,
      target = false,
      effect = "energy",
    },
    {
      name = "drunk",
      delay = 11,
      radius = 6,
      duration = 25000,
      target = false,
      effect = "purplenote",
    },
    {
      name = "poison",
      delay = 9,
      min = 0,
      max = -600,
      length = 8,
      spread = 3,
      effect = "poison",
    },
  },
  defenses = {
    armor = 50,
    defense = 45,
    spells = {
      {
        name = "healing",
        delay = 25,
        min = 400,
        max = 600,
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
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  elements = {
    physical = 50,
    fire = 70,
    energy = 70,
    earth = 70,
  },
  voices = {
    { text = "You can't run or hide forever!", yell = false },
    { text = "I'm the executioner of the Seven!", yell = false },
    { text = "The final punishment awaits you!", yell = false },
    { text = "The judgement is guilty! The sentence is death!", yell = false },
  },
  loot = {
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 3725, chance = 88000, count_max = 30 }, -- brown mushroom
    { id = 3031, chance = 88000, count_max = 190 }, -- gold coin
    { id = 5880, chance = 39000, count_max = 10 }, -- iron ore
    { id = 5925, chance = 32000, count_max = 20 }, -- hardened bone
    { id = 7391, chance = 24000 }, -- thaian sword
    { id = 3062, chance = 23000 }, -- mind stone
    { id = 3392, chance = 22000 }, -- royal helmet
    { id = 5741, chance = 21000 }, -- skull helmet
    { id = 3369, chance = 20000 }, -- warrior helmet
    { id = 3035, chance = 20000, count_max = 26 }, -- platinum coin
    { id = 3061, chance = 17000 }, -- life crystal
    { id = 3060, chance = 17000 }, -- orb
    { id = 3280, chance = 15000 }, -- fire sword
    { id = 5892, chance = 14200 }, -- huge chunk of crude iron
    { id = 5668, chance = 12500 }, -- mysterious voodoo skull
    { id = 3307, chance = 12000 }, -- scimitar
    { id = 7385, chance = 11000 }, -- crimson sword
    { id = 3271, chance = 9600 }, -- spike sword
    { id = 5954, chance = 9000, count_max = 2 }, -- demon horn
    { id = 7402, chance = 8200 }, -- dragon slayer
    { id = 3373, chance = 8200 }, -- strange helmet
    { id = 5891, chance = 7500 }, -- enchanted chicken wing
    { id = 3281, chance = 7500 }, -- giant sword
    { id = 7417, chance = 6900 }, -- runed sword
    { id = 3385, chance = 6200 }, -- crown helmet
    { id = 5885, chance = 5500 }, -- flask of warrior's sweat
    { id = 4853, chance = 4800 }, -- ectoplasm container
    { id = 6103, chance = 2000 }, -- unholy boo
  },
}
