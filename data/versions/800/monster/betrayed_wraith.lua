-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/betrayed wraith.xml.
return {
  schema = 1,
  name = "betrayed wraith",
  description = "a betrayed wraith",
  race = "undead",
  experience = 3500,
  speed = 115,
  mana_cost = 0,
  health = 4200,
  max_health = 4200,
  outfit = {
    look_type = 233,
    corpse = 6315,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 0, most_damage = 30, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 300,
  },
  attacks = {
    {
      name = "melee",
      skill = 100,
      attack = 80,
    },
    {
      name = "speed",
      delay = 20,
      range = 7,
      duration = 3000,
      speed = -100,
      target = true,
      shoot = "death",
      effect = "mortarea",
    },
  },
  defenses = {
    armor = 55,
    defense = 55,
    spells = {
      {
        name = "healing",
        delay = 30,
        min = 350,
        max = 600,
        effect = "blueshimmer",
      },
      {
        name = "invisible",
        delay = 10,
        duration = 5000,
        effect = "redspark",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 57,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = true,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Rrrah!", yell = false },
    { text = "Gnarr!", yell = false },
    { text = "Tcharrr!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 198 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 8 }, -- platinum coin
    { id = 6558, chance = 65200 }, -- concentrated demonic blood
    { id = 3450, chance = 50000, count_max = 15 }, -- power bolt
    { id = 3028, chance = 11800, count_max = 4 }, -- small diamond
    { id = 5944, chance = 9000 }, -- soul orb
    { id = 5021, chance = 8000, count_max = 2 }, -- orichalcum pearl
    { id = 6299, chance = 400 }, -- death ring
    { id = 5741, chance = 400 }, -- skull helmet
    { id = 5799, chance = 100 }, -- golden figurine
  },
}
