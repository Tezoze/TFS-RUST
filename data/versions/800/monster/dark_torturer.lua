-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/dark torturer.xml.
return {
  schema = 1,
  name = "dark torturer",
  description = "a dark torturer",
  race = "undead",
  experience = 4650,
  speed = 120,
  mana_cost = 0,
  health = 7350,
  max_health = 7350,
  outfit = {
    look_type = 234,
    corpse = 6330,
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
      delay = 10,
      min = 0,
      max = -781,
      range = 7,
      shoot = "throwingknife",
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
        max = 250,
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
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "You like it, don't you?", yell = false },
    { text = "IahaEhheAie!", yell = false },
    { text = "It's party time!", yell = false },
    { text = "Harrr, Harrr!", yell = false },
    { text = "The torturer is in!", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 40000, count_max = 99 }, -- gold coin
    { id = 3582, chance = 60000, count_max = 2 }, -- ham
    { id = 3035, chance = 55000, count_max = 8 }, -- platinum coin
    { id = 6558, chance = 33300, count_max = 3 }, -- concentrated demonic blood
    { id = 5944, chance = 23000 }, -- soul orb
    { id = 3554, chance = 1100 }, -- steel boots
    { id = 7412, chance = 1000 }, -- butcher's axe
    { id = 3461, chance = 5200 }, -- saw
    { id = 6299, chance = 2000 }, -- death ring
    { id = 5479, chance = 2200 }, -- cat's paw
    { id = 5021, chance = 2700, count_max = 2 }, -- orichalcum pearl
    { id = 3364, chance = 100 }, -- golden legs
    { id = 7388, chance = 200 }, -- vile axe
  },
}
