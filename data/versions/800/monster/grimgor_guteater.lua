-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/scrapper/grimgor guteater.xml.
return {
  schema = 1,
  name = "Grimgor Guteater",
  description = "Grimgor Guteater",
  race = "blood",
  experience = 670,
  speed = 80,
  mana_cost = 0,
  health = 1155,
  max_health = 1155,
  outfit = {
    look_type = 2,
    corpse = 7349,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 105,
      attack = 40,
    },
    {
      name = "physical",
      delay = 60,
      min = 0,
      max = -100,
      shoot = "throwingstar",
    },
  },
  defenses = {
    armor = 35,
    defense = 35,
    spells = {
      {
        name = "invisible",
        delay = 5,
        duration = 3000,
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
  elements = {
    energy = 80,
    earth = 110,
  },
  voices = {
    { text = "Don't run, You're burning off precious fat.", yell = false },
  },
}
