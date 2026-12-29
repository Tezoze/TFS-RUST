-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/frost giantess.xml.
return {
  schema = 1,
  name = "frost giantess",
  description = "a frost giantess",
  race = "blood",
  experience = 150,
  speed = 59,
  mana_cost = 490,
  health = 275,
  max_health = 275,
  outfit = {
    look_type = 265,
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
    target_distance = 4,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 30,
    },
    {
      name = "physical",
      delay = 30,
      min = 0,
      max = -90,
      range = 7,
      shoot = "largerock",
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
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
  elements = {
    fire = 80,
    energy = 110,
  },
  voices = {
    { text = "Ymirs Mjalle!", yell = false },
    { text = "No run so much, must stay fat!", yell = false },
    { text = "Horre, Sjan Flan!", yell = false },
    { text = "Damned fast food.", yell = false },
    { text = "Come kiss the cook!", yell = false },
  },
  loot = {
    { id = 3031, chance = 80000, count_max = 40 }, -- gold coin
    { id = 3582, chance = 20900, count_max = 2 }, -- ham
    { id = 3294, chance = 7900 }, -- short sword
    { id = 7441, chance = 2000 }, -- ice cube
    { id = 3413, chance = 1400 }, -- battle shield
    { id = 7460, chance = 300 }, -- norse shield
    { id = 1781, chance = 10300, count_max = 3 }, -- small stone
    { id = 3093, chance = 7000 }, -- club ring
    { id = 3384, chance = 100 }, -- dark helmet
    { id = 7290, chance = 1000 }, -- shard
    { id = 268, chance = 900 }, -- grass
  },
}
