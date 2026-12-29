-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/greenhorn/rocky.xml.
return {
  schema = 1,
  name = "Rocky",
  description = "Rocky",
  race = "undead",
  experience = 190,
  speed = 45,
  mana_cost = 0,
  health = 250,
  max_health = 250,
  outfit = {
    look_type = 95,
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
      skill = 30,
      attack = 40,
    },
  },
  defenses = {
    armor = 30,
    defense = 30,
    spells = {
      {
        name = "healing",
        delay = 50,
        min = 15,
        max = 35,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = true,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  elements = {
    fire = 90,
  },
  voices = {
    { text = "Another little gladiator!", yell = false },
    { text = "Come into my embrace.", yell = false },
  },
}
