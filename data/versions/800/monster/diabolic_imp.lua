-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/diabolic imp.xml.
return {
  schema = 1,
  name = "diabolic imp",
  description = "a diabolic imp",
  race = "fire",
  experience = 1950,
  speed = 110,
  mana_cost = 0,
  health = 2900,
  max_health = 2900,
  outfit = {
    look_type = 237,
    corpse = 6363,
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
    target_distance = 4,
    run_health = 400,
  },
  attacks = {
    {
      name = "melee",
      skill = 70,
      attack = 60,
      poison_cycles = 160,
    },
    {
      name = "fire",
      delay = 20,
      min = -100,
      max = -240,
      range = 7,
      radius = 4,
      target = true,
      shoot = "fire",
      effect = "firearea",
    },
    {
      name = "fire",
      delay = 10,
      min = -300,
      max = -430,
      range = 7,
      radius = 2,
      target = true,
      shoot = "fire",
      effect = "firearea",
    },
  },
  defenses = {
    armor = 25,
    defense = 25,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 650,
        max = 800,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 2000,
        speed = 50,
        effect = "redshimmer",
      },
      {
        name = "invisible",
        delay = 10,
        duration = 1000,
        effect = "teleport",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Muahaha!", yell = false },
    { text = "He he he.", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 40000, count_max = 97 }, -- gold coin
    { id = 3451, chance = 50000 }, -- pitchfork
    { id = 6558, chance = 25000, count_max = 2 }, -- concentrated demonic blood
    { id = 3147, chance = 16600, count_max = 2 }, -- blank rune
    { id = 3415, chance = 8100 }, -- guardian shield
    { id = 3471, chance = 8800 }, -- cleaver
    { id = 3307, chance = 5600 }, -- scimitar
    { id = 5944, chance = 7200 }, -- soul orb
    { id = 3031, chance = 3300, count_max = 7 }, -- gold coin
    { id = 3033, chance = 2200, count_max = 3 }, -- small amethyst
    { id = 3049, chance = 2700 }, -- stealth ring
    { id = 3275, chance = 1900 }, -- double axe
    { id = 6299, chance = 100 }, -- death ring
    { id = 3069, chance = 800 }, -- volcanic rod
  },
}
