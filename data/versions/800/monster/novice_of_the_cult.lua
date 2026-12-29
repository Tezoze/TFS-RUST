-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/novice of the cult.xml.
return {
  schema = 1,
  name = "novice of the cult",
  description = "a novice of the cult",
  race = "blood",
  experience = 100,
  speed = 62,
  mana_cost = 0,
  health = 285,
  max_health = 285,
  outfit = {
    look_type = 133,
    look_head = 114,
    look_body = 95,
    look_legs = 114,
    look_feet = 114,
    corpse = 6080,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = true,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 40,
  },
  attacks = {
    {
      name = "melee",
      skill = 55,
      attack = 20,
      poison_cycles = 10,
    },
    {
      name = "lifedrain",
      delay = 15,
      min = -20,
      max = -80,
      range = 7,
      target = true,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 15,
    defense = 10,
    spells = {
      {
        name = "healing",
        delay = 17,
        min = 30,
        max = 50,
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
    paralyze = false,
    invisible = false,
  },
  voices = {
    { text = "Fear us!", yell = false },
    { text = "You will not tell anyone what you have seen.", yell = false },
    { text = "Your curiosity will be punished!", yell = false },
  },
  summons = {
    max = 1,
    { name = "Chicken", delay = 20, max = 1 },
  },
  loot = {
    { id = 3031, chance = 13800, count_max = 39 }, -- gold coin
    { id = 3286, chance = 5200 }, -- mace
    { id = 3028, chance = 700 }, -- small diamond
    { id = 3572, chance = 3700 }, -- scarf
    { id = 6087, chance = 1700 }, -- music sheet
    { id = 2843, chance = 1100 }, -- book
    { id = 3097, chance = 1000 }, -- dwarven ring
    { id = 3083, chance = 900 }, -- garlic necklace
    { id = 3074, chance = 1100 }, -- wand of vortex
    { id = 5810, chance = 1000 }, -- voodoo doll
  },
}
