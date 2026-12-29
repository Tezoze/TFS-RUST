-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/warlord/the masked marauder.xml.
return {
  schema = 1,
  name = "The Masked Marauder",
  description = "The Masked Marauder",
  race = "blood",
  experience = 3500,
  speed = 85,
  mana_cost = 0,
  health = 6800,
  max_health = 6800,
  outfit = {
    look_type = 234,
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
      attack = 160,
    },
    {
      name = "physical",
      delay = 40,
      min = -38,
      max = -150,
      shoot = "throwingknife",
    },
  },
  defenses = {
    armor = 25,
    defense = 35,
    spells = {
      {
        name = "healing",
        delay = 50,
        min = 75,
        max = 125,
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
    energy = 70,
  },
  voices = {
    { text = "Didn't you leave your house door open?", yell = false },
    { text = "Oops, your shoelaces are open!", yell = false },
    { text = "Look! It's Ferumbras behind you!", yell = false },
    { text = "Stop! I give up!", yell = false },
  },
}
