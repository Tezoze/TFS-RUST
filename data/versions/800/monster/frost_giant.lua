-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/frost giant.xml.
return {
  schema = 1,
  name = "frost giant",
  description = "a frost giant",
  race = "blood",
  experience = 150,
  speed = 57,
  mana_cost = 490,
  health = 270,
  max_health = 270,
  outfit = {
    look_type = 257,
    corpse = 7330,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 45,
      attack = 40,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -90,
      range = 7,
      shoot = "largerock",
    },
  },
  defenses = {
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 85,
        effect = "redshimmer",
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
    { text = "Hmm Humansoup", yell = false },
    { text = "Stand still ya tasy snack!", yell = false },
    { text = "Joh Thun!", yell = false },
    { text = "Brore Smode!", yell = false },
    { text = "Horre Sjan Flan!", yell = false },
    { text = "Forle Bramma!", yell = false },
  },
  loot = {
    { id = 3031, chance = 82000, count_max = 40 }, -- gold coin
    { id = 3577, chance = 4900, count_max = 2 }, -- meat
    { id = 3294, chance = 8100 }, -- short sword
    { id = 7441, chance = 2100 }, -- ice cube
    { id = 3413, chance = 1300 }, -- battle shield
    { id = 3269, chance = 500 }, -- halberd
    { id = 7460, chance = 200 }, -- norse shield
    { id = 3384, chance = 100 }, -- dark helmet
    { id = 7290, chance = 600 }, -- shard
    { id = 3093, chance = 100 }, -- club ring
  },
}
