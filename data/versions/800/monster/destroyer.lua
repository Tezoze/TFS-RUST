-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/destroyer.xml.
return {
  schema = 1,
  name = "destroyer",
  description = "a destroyer",
  race = "undead",
  experience = 2500,
  speed = 135,
  mana_cost = 0,
  health = 3700,
  max_health = 3700,
  outfit = {
    look_type = 236,
    corpse = 6319,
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
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 90,
      attack = 100,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -200,
      range = 7,
      shoot = "largerock",
    },
  },
  defenses = {
    armor = 30,
    defense = 30,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 70,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = true,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "COME HERE AND DIE!", yell = false },
    { text = "Destructiooooon!", yell = false },
    { text = "It's a good day to destroy!", yell = false },
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 40000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 40000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 60000, count_max = 41 }, -- gold coin
    { id = 3577, chance = 50000, count_max = 6 }, -- meat
    { id = 3304, chance = 14200 }, -- crowbar
    { id = 3449, chance = 12500, count_max = 12 }, -- burst arrow
    { id = 3383, chance = 10000 }, -- dark armor
    { id = 3033, chance = 7600, count_max = 2 }, -- small amethyst
    { id = 5944, chance = 6600 }, -- soul orb
    { id = 3456, chance = 6200 }, -- pick
    { id = 3357, chance = 4300 }, -- plate armor
    { id = 3035, chance = 4100, count_max = 3 }, -- platinum coin
    { id = 3281, chance = 1600 }, -- giant sword
    { id = 7419, chance = 1000 }, -- dreaded cleaver
    { id = 3554, chance = 900 }, -- steel boots
    { id = 3008, chance = 500 }, -- crystal necklace
    { id = 3062, chance = 500 }, -- mind stone
    { id = 6299, chance = 100 }, -- death ring
    { id = 5741, chance = 100 }, -- skull helmet
  },
}
