-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/ghazbaran.xml.
return {
  schema = 1,
  name = "Ghazbaran",
  description = "ghazbaran",
  race = "fire",
  experience = 15000,
  speed = 114,
  mana_cost = 0,
  health = 60000,
  max_health = 60000,
  outfit = {
    look_type = 12,
    look_head = 0,
    look_body = 123,
    look_legs = 97,
    look_feet = 94,
    corpse = 6068,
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
    run_health = 3500,
  },
  attacks = {
    {
      name = "melee",
      skill = 250,
      attack = 199,
    },
    {
      name = "manadrain",
      delay = 10,
      min = 0,
      max = -1000,
      range = 7,
    },
    {
      name = "physical",
      delay = 34,
      min = 0,
      max = -2000,
      range = 7,
      shoot = "largerock",
      effect = "redspark",
    },
    {
      name = "speed",
      delay = 15,
      range = 7,
      duration = 15000,
      speed = -55,
      shoot = "throwingknife",
    },
    {
      name = "physical",
      delay = 20,
      min = 0,
      max = -800,
      range = 7,
      radius = 7,
      target = false,
      effect = "poison",
    },
  },
  defenses = {
    armor = 55,
    defense = 65,
    spells = {
      {
        name = "healing",
        delay = 35,
        min = 400,
        max = 6000,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 80,
        duration = 6000,
        speed = 125,
        effect = "redshimmer",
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
  elements = {
    physical = 99,
  },
  voices = {
    { text = "COME AND GIVE ME SOME AMUSEMENT", yell = false },
    { text = "IS THAT THE BEST YOU HAVE TO OFFER, TIBIANS?", yell = true },
    { text = "I AM GHAZBARAN OF THE TRIANGLE... AND I AM HERE TO CHALLENGE YOU ALL.", yell = true },
    { text = "FLAWLESS VICTORY!", yell = true },
  },
  summons = {
    max = 4,
    { name = "Deathslicer", delay = 20 },
  },
  loot = {
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 3035, chance = 100000, count_max = 69 }, -- platinum coin
    { id = 5954, chance = 33300, count_max = 2 }, -- demon horn
    { id = 3028, chance = 30000, count_max = 5 }, -- small diamond
    { id = 6299, chance = 28000 }, -- death ring
    { id = 3026, chance = 26000, count_max = 15 }, -- white pearl
    { id = 3062, chance = 23000 }, -- mind stone
    { id = 3098, chance = 23000 }, -- ring of healing
    { id = 3033, chance = 23000, count_max = 17 }, -- small amethyst
    { id = 3032, chance = 23000, count_max = 10 }, -- small emerald
    { id = 2850, chance = 21000 }, -- blue tome
    { id = 3038, chance = 21000 }, -- green gem
    { id = 3060, chance = 21000 }, -- orb
    { id = 3029, chance = 21000, count_max = 10 }, -- small sapphire
    { id = 3063, chance = 20000 }, -- gold ring
    { id = 7405, chance = 17000 }, -- havoc blade
    { id = 7368, chance = 15000, count_max = 44 }, -- assassin star
    { id = 3041, chance = 15000 }, -- blue gem
    { id = 7433, chance = 15000 }, -- ravenwing
    { id = 6553, chance = 15000 }, -- ruthless axe
    { id = 2993, chance = 15000 }, -- teddy bear
    { id = 3420, chance = 13000 }, -- demon shield
    { id = 3061, chance = 13000 }, -- life crystal
    { id = 3048, chance = 13000 }, -- might ring
    { id = 3049, chance = 13000 }, -- stealth ring
    { id = 3034, chance = 13000, count_max = 7 }, -- talon
    { id = 3027, chance = 10000, count_max = 14 }, -- black pearl
    { id = 3007, chance = 10000 }, -- crystal ring
    { id = 3058, chance = 10000 }, -- strange symbol
    { id = 3335, chance = 10000 }, -- twin axe
    { id = 3360, chance = 8700 }, -- golden armor
    { id = 3555, chance = 8700 }, -- golden boots
    { id = 3366, chance = 8700 }, -- magic plate armor
    { id = 7455, chance = 6500 }, -- mythril axe
  },
}
