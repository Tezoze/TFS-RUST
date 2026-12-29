-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/plaguesmith.xml.
return {
  schema = 1,
  name = "plaguesmith",
  description = "a plaguesmith",
  race = "venom",
  experience = 4500,
  speed = 120,
  mana_cost = 0,
  health = 8250,
  max_health = 8250,
  outfit = {
    look_type = 247,
    corpse = 6515,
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
    run_health = 500,
  },
  attacks = {
    {
      name = "melee",
      skill = 100,
      attack = 98,
      poison_cycles = 200,
    },
    {
      name = "poison",
      delay = 15,
      min = -60,
      max = -114,
      radius = 4,
      target = false,
      effect = "poison",
    },
    {
      name = "poison",
      delay = 10,
      min = -100,
      max = -350,
      length = 5,
      spread = 3,
      effect = "yellowbubble",
    },
    {
      name = "speed",
      delay = 15,
      radius = 4,
      duration = 30000,
      speed = -100,
      target = false,
      effect = "poison",
    },
  },
  defenses = {
    armor = 40,
    defense = 40,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 200,
        max = 280,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 60,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "You are looking a bit feverish!", yell = false },
    { text = "You don't look that good!", yell = false },
    { text = "Hachoo!", yell = false },
    { text = "Cough Cough", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 40000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 65 }, -- gold coin
    { id = 3122, chance = 60000 }, -- dirty cape
    { id = 3120, chance = 50000 }, -- moldy cheese
    { id = 3282, chance = 29000 }, -- morning star
    { id = 3265, chance = 20000 }, -- two handed sword
    { id = 3409, chance = 20000 }, -- steel shield
    { id = 3110, chance = 20000 }, -- piece of iron
    { id = 3305, chance = 20000 }, -- battle hammer
    { id = 5944, chance = 11100 }, -- soul orb
    { id = 3035, chance = 7100, count_max = 2 }, -- platinum coin
    { id = 3371, chance = 6200 }, -- knight legs
    { id = 3033, chance = 5000, count_max = 3 }, -- small amethyst
    { id = 3093, chance = 4700 }, -- club ring
    { id = 3092, chance = 4300 }, -- axe ring
    { id = 3279, chance = 2100 }, -- war hammer
    { id = 3017, chance = 2000 }, -- silver brooch
    { id = 5887, chance = 1200 }, -- piece of royal steel
    { id = 3554, chance = 1100 }, -- steel boots
    { id = 5889, chance = 1000 }, -- piece of draconian steel
    { id = 5888, chance = 1000 }, -- piece of hell steel
    { id = 3332, chance = 900 }, -- hammer of wrath
    { id = 3010, chance = 300 }, -- emerald bangle
    { id = 3103, chance = 10000 }, -- cornucopia
  },
}
