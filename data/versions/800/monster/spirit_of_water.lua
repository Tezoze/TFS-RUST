-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/scrapper/spirit of water.xml.
return {
  schema = 1,
  name = "spirit of water",
  description = "Spirit Of Water",
  race = "undead",
  experience = 850,
  speed = 60,
  mana_cost = 0,
  health = 1517,
  max_health = 1517,
  outfit = {
    look_type = 11,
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
      skill = 70,
      attack = 100,
    },
    {
      name = "poisonfield",
      delay = 50,
      shoot = "poison",
    },
    {
      name = "physical",
      delay = 40,
      min = -1,
      max = -120,
      spread = 3,
      effect = "bluebubble",
    },
  },
  defenses = {
    armor = 0,
    defense = 0,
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
    energy = 110,
  },
  voices = {
    { text = "Blubb", yell = false },
  },
}
