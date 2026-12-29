-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara hydromancer.xml.
return {
  schema = 1,
  name = "quara hydromancer",
  description = "a quara hydromancer",
  race = "blood",
  experience = 800,
  speed = 130,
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
    run_health = 30,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 40,
      poison_cycles = 100,
    },
    {
      name = "lifedrain",
      delay = 9,
      min = -100,
      max = -180,
      length = 8,
      spread = 0,
      effect = "bubbles",
    },
    {
      name = "lifedrain",
      delay = 12,
      min = -90,
      max = -150,
      radius = 3,
      target = false,
      effect = "redshimmer",
    },
    {
      name = "lifedrain",
      delay = 7,
      min = -170,
      max = -240,
      length = 8,
      spread = 3,
      effect = "greenshimmer",
    },
    {
      name = "lifedrain",
      delay = 8,
      min = 0,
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
    { text = "Teech tsha tshul!", yell = false },
    { text = "Quara tsha Fach!", yell = false },
    { text = "Tssssha Quara!", yell = false },
    { text = "Blubber.", yell = false },
    { text = "Blup.", yell = false },
  },
  loot = {
    { id = 3289, chance = 10600 }, -- staff
    { id = 3581, chance = 5400 }, -- shrimp
    { id = 3031, chance = 24100, count_max = 88 }, -- gold coin
    { id = 3027, chance = 2400 }, -- black pearl
    { id = 3125, chance = 5100 }, -- remains of a fish
    { id = 3032, chance = 1400 }, -- small emerald
    { id = 3098, chance = 900 }, -- ring of healing
    { id = 3073, chance = 1400 }, -- wand of cosmic energy
    { id = 3026, chance = 2400 }, -- white pearl
    { id = 3370, chance = 800 }, -- knight armor
    { id = 5895, chance = 1500 }, -- fish fin
  },
}
