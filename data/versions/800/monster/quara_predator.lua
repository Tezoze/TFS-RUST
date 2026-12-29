-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara predator.xml.
return {
  schema = 1,
  name = "quara predator",
  description = "a quara predator",
  race = "blood",
  experience = 1600,
  speed = 130,
  mana_cost = 0,
  health = 2200,
  max_health = 2200,
  outfit = {
    look_type = 20,
    corpse = 6067,
  },
  change_target = { chance = 0, interval = 1000 },
  target_strategy = { nearest = 50, weakest = 15, most_damage = 15, random = 20 },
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
      attack = 235,
    },
  },
  defenses = {
    armor = 40,
    defense = 45,
    spells = {
      {
        name = "speed",
        delay = 15,
        speed = 75,
        effect = "greenshimmer",
      },
      {
        name = "healing",
        delay = 12,
        min = 200,
        max = 240,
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
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Rrrah!", yell = false },
    { text = "Rraaar!", yell = false },
  },
  loot = {
    { id = 3031, chance = 23300, count_max = 100 }, -- gold coin
    { id = 3031, chance = 23300, count_max = 58 }, -- gold coin
    { id = 3275, chance = 30600 }, -- double axe
    { id = 3111, chance = 10700 }, -- fishbone
    { id = 3028, chance = 5400 }, -- small diamond
    { id = 5741, chance = 900 }, -- skull helmet
    { id = 3581, chance = 5400 }, -- shrimp
    { id = 5895, chance = 2400 }, -- fish fin
  },
}
