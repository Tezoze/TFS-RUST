-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara hydromancer scout.xml.
return {
  schema = 1,
  name = "quara hydromancer scout",
  description = "a quara hydromancer scout",
  race = "undead",
  experience = 800,
  speed = 70,
  mana_cost = 0,
  health = 1100,
  max_health = 1100,
  outfit = {
    look_type = 47,
    corpse = 6066,
  },
  change_target = { chance = 20, interval = 1000 },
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
      skill = 30,
      attack = 20,
    },
    {
      name = "lifedrain",
      delay = 9,
      min = -125,
      max = -250,
      length = 8,
      spread = 0,
      effect = "bubbles",
    },
    {
      name = "lifedrain",
      delay = 12,
      min = -130,
      max = -165,
      radius = 3,
      target = false,
      effect = "redshimmer",
    },
    {
      name = "lifedrain",
      delay = 7,
      min = 0,
      max = -210,
      length = 8,
      spread = 3,
      effect = "greenspark",
    },
    {
      name = "lifedrain",
      delay = 8,
      min = -45,
      max = -170,
      range = 7,
      target = true,
      effect = "redshimmer",
    },
    {
      name = "speed",
      delay = 10,
      range = 7,
      duration = 5000,
      speed = -100,
    },
  },
  defenses = {
    armor = 15,
    defense = 18,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 100,
        max = 120,
        effect = "blueshimmer",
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
    { text = "Qua hah tsh!", yell = false },
  },
  loot = {
    { id = 3031, chance = 23100, count_max = 90 }, -- gold coin
    { id = 3073, chance = 1400 }, -- wand of cosmic energy
    { id = 3289, chance = 11100 }, -- staff
    { id = 3125, chance = 10700 }, -- remains of a fish
    { id = 5895, chance = 1500 }, -- fish fin
    { id = 3026, chance = 2700 }, -- white pearl
    { id = 3032, chance = 1600 }, -- small emerald
    { id = 3027, chance = 2500 }, -- black pearl
    { id = 3098, chance = 800 }, -- ring of healing
    { id = 3370, chance = 800 }, -- knight armor
  },
}
