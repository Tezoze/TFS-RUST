-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/crystal spider.xml.
return {
  schema = 1,
  name = "crystal spider",
  description = "a crystal spider",
  race = "undead",
  experience = 900,
  speed = 62,
  mana_cost = 0,
  health = 1250,
  max_health = 1250,
  outfit = {
    look_type = 263,
    corpse = 7344,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 40,
      attack = 100,
      poison_cycles = 8,
    },
    {
      name = "speed",
      delay = 15,
      range = 7,
      radius = 6,
      duration = 15000,
      speed = -95,
      target = false,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 15,
      min = -50,
      max = -100,
      range = 7,
      target = true,
      shoot = "snowball",
      effect = "poff",
    },
    {
      name = "speed",
      delay = 20,
      range = 7,
      duration = 10000,
      speed = -75,
      target = true,
      shoot = "snowball",
    },
  },
  defenses = {
    armor = 40,
    defense = 40,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 71,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  elements = {
    earth = 80,
    energy = 120,
  },
  voices = {
    { text = "Screeech!", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 92 }, -- gold coin
    { id = 237, chance = 14800 }, -- sand
    { id = 3357, chance = 10000 }, -- plate armor
    { id = 7364, chance = 6200, count_max = 6 }, -- sniper arrow
    { id = 3357, chance = 5200 }, -- plate armor
    { id = 3351, chance = 4500 }, -- steel helmet
    { id = 7449, chance = 200 }, -- crystal sword
    { id = 3008, chance = 1700 }, -- crystal necklace
    { id = 3007, chance = 1500 }, -- crystal ring
    { id = 5879, chance = 1900 }, -- spider silk
    { id = 3053, chance = 1500 }, -- time ring
    { id = 7290, chance = 700 }, -- shard
    { id = 3371, chance = 600 }, -- knight legs
    { id = 3370, chance = 500 }, -- knight armor
    { id = 829, chance = 600 }, -- gravel
    { id = 3055, chance = 100 }, -- platinum amulet
    { id = 7437, chance = 100 }, -- sapphire hammer
    { id = 5801, chance = 100 }, -- key ring
  },
}
