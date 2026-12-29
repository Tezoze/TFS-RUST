-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/spectre.xml.
return {
  schema = 1,
  name = "spectre",
  description = "a spectre",
  race = "undead",
  experience = 2100,
  speed = 115,
  mana_cost = 0,
  health = 1350,
  max_health = 1350,
  outfit = {
    look_type = 235,
    look_head = 20,
    corpse = 6347,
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
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 65,
      attack = 82,
      poison_cycles = 300,
    },
    {
      name = "drunk",
      delay = 15,
      radius = 4,
      duration = 6000,
      target = false,
      effect = "purplenote",
    },
    {
      name = "manadrain",
      delay = 15,
      min = -100,
      max = -400,
      range = 7,
    },
    {
      name = "lifedrain",
      delay = 20,
      min = -300,
      max = -550,
      range = 7,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 35,
    defense = 35,
    spells = {
      {
        name = "healing",
        delay = 25,
        min = 100,
        max = 250,
        effect = "blueshimmer",
      },
      {
        name = "healing",
        delay = 10,
        min = 370,
        max = 700,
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
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Revenge ... is so ... sweet!", yell = false },
    { text = "Life...force! Feed me your... lifeforce!", yell = false },
  },
  loot = {
    { id = 3031, chance = 33000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 33000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 33000, count_max = 97 }, -- gold coin
    { id = 3147, chance = 30300, count_max = 2 }, -- blank rune
    { id = 3035, chance = 3800, count_max = 7 }, -- platinum coin
    { id = 5944, chance = 6000 }, -- soul orb
    { id = 3049, chance = 100 }, -- stealth ring
    { id = 3073, chance = 9800 }, -- wand of cosmic energy
    { id = 3260, chance = 9600 }, -- lyre
    { id = 3017, chance = 800 }, -- silver brooch
    { id = 5909, chance = 3800 }, -- white piece of cloth
    { id = 6299, chance = 200 }, -- death ring
    { id = 3017, chance = 100 }, -- silver brooch
    { id = 3019, chance = 100 }, -- demonbone amulet
  },
}
