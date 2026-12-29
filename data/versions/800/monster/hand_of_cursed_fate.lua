-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/hand of cursed fate.xml.
return {
  schema = 1,
  name = "hand of cursed fate",
  description = "a hand of cursed fate",
  race = "blood",
  experience = 5000,
  speed = 130,
  mana_cost = 0,
  health = 7500,
  max_health = 7500,
  outfit = {
    look_type = 230,
    corpse = 6311,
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
    run_health = 3500,
  },
  attacks = {
    {
      name = "melee",
      skill = 70,
      attack = 130,
      poison_cycles = 380,
    },
    {
      name = "manadrain",
      delay = 15,
      min = 0,
      max = -920,
      range = 1,
    },
    {
      name = "drunk",
      delay = 10,
      radius = 4,
      duration = 3000,
      target = false,
      effect = "mortarea",
    },
    {
      name = "lifedrain",
      delay = 15,
      min = -220,
      max = -880,
      range = 1,
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 25,
    defense = 25,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 70,
        effect = "redshimmer",
      },
      {
        name = "invisible",
        delay = 10,
        duration = 8000,
        effect = "blueshimmer",
      },
      {
        name = "healing",
        delay = 20,
        min = 100,
        max = 250,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = true,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 60000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 67 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 7 }, -- platinum coin
    { id = 6558, chance = 30000, count_max = 4 }, -- concentrated demonic blood
    { id = 5944, chance = 31100 }, -- soul orb
    { id = 3029, chance = 11000, count_max = 4 }, -- small sapphire
    { id = 3062, chance = 9000 }, -- mind stone
    { id = 3010, chance = 3500 }, -- emerald bangle
    { id = 3084, chance = 8700 }, -- protection amulet
    { id = 3071, chance = 5500 }, -- wand of inferno
    { id = 3370, chance = 4500 }, -- knight armor
    { id = 6299, chance = 1700 }, -- death ring
    { id = 3381, chance = 1400 }, -- crown armor
    { id = 3051, chance = 3100 }, -- energy ring
    { id = 3055, chance = 1000 }, -- platinum amulet
    { id = 3324, chance = 700 }, -- skull staff
    { id = 3036, chance = 700 }, -- violet gem
    { id = 3037, chance = 5900 }, -- yellow gem
    { id = 3079, chance = 500 }, -- boots of haste
    { id = 5799, chance = 100 }, -- golden figurine
    { id = 5668, chance = 200 }, -- mysterious voodoo skull
    { id = 3155, chance = 4200, count_max = 8 }, -- spell rune
    { id = 7414, chance = 500 }, -- abyss hammer
  },
}
