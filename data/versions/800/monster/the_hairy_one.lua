-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/greenhorn/the hairy one.xml.
return {
  schema = 1,
  name = "The Hairy One",
  description = "The Hairy One",
  race = "blood",
  experience = 115,
  speed = 80,
  mana_cost = 0,
  health = 325,
  max_health = 325,
  outfit = {
    look_type = 116,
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
      skill = 10,
      attack = 70,
    },
  },
  defenses = {
    armor = 3,
    defense = 5,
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
    energy = 95,
    fire = 120,
  },
  voices = {
    { text = "Hugah!", yell = false },
    { text = "Ungh! Ungh!", yell = false },
  },
}
