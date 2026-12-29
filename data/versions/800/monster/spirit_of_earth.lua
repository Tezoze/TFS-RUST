-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/scrapper/spirit of earth.xml.
return {
  schema = 1,
  name = "spirit of earth",
  description = "Spirit Of Earth",
  race = "undead",
  experience = 800,
  speed = 50,
  mana_cost = 0,
  health = 1294,
  max_health = 1294,
  outfit = {
    look_type = 67,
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
      skill = 50,
      attack = 60,
    },
  },
  defenses = {
    armor = 30,
    defense = 32,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  elements = {
    energy = 50,
    fire = 105,
  },
  voices = {
    { text = "Show your strengh ... or perish.", yell = false },
  },
}
