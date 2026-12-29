-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate marauder.xml.
return {
  schema = 1,
  name = "pirate marauder",
  description = "a pirate marauder",
  race = "blood",
  experience = 125,
  speed = 70,
  mana_cost = 490,
  health = 210,
  max_health = 210,
  outfit = {
    look_type = 93,
    corpse = 6080,
  },
  change_target = { chance = 100, interval = 1000 },
  target_strategy = { nearest = 0, weakest = 100, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 25,
  },
  attacks = {
    {
      name = "melee",
      skill = 60,
      attack = 40,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -40,
      range = 7,
      shoot = "spear",
    },
  },
  defenses = {
    armor = 15,
    defense = 20,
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
  voices = {
    { text = "Plundeeeeer!", yell = false },
    { text = "Give up!", yell = false },
    { text = "Hiyaa!", yell = false },
  },
  loot = {
    { id = 3031, chance = 30900, count_max = 40 }, -- gold coin
    { id = 5927, chance = 1000 }, -- pirate bag
    { id = 2920, chance = 9900 }, -- torch
    { id = 3358, chance = 3300 }, -- chain armor
    { id = 6097, chance = 1000 }, -- hook
    { id = 3277, chance = 4000, count_max = 2 }, -- spear
    { id = 5090, chance = 1400 }, -- treasure map
    { id = 6126, chance = 1000 }, -- peg leg
    { id = 3410, chance = 5500 }, -- plate shield
    { id = 5917, chance = 1500 }, -- bandana
    { id = 5552, chance = 500 }, -- rum flask
    { id = 6098, chance = 1000 }, -- eye patch
    { id = 5928, chance = 600 }, -- empty goldfish bowl
    { id = 5792, chance = 600 }, -- dice
  },
}
