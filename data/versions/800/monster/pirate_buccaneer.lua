-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate buccaneer.xml.
return {
  schema = 1,
  name = "pirate buccaneer",
  description = "a pirate buccaneer",
  race = "blood",
  experience = 250,
  speed = 68,
  mana_cost = 595,
  health = 425,
  max_health = 425,
  outfit = {
    look_type = 97,
    corpse = 6080,
  },
  change_target = { chance = 100, interval = 1000 },
  target_strategy = { nearest = 0, weakest = 100, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 50,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 80,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -100,
      range = 7,
      shoot = "throwingknife",
    },
  },
  defenses = {
    armor = 25,
    defense = 23,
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
    { text = "Give up!", yell = false },
    { text = "Hiyaa", yell = false },
    { text = "Plundeeeeer!", yell = false },
  },
  loot = {
    { id = 3031, chance = 27500, count_max = 59 }, -- gold coin
    { id = 6095, chance = 1500 }, -- pirate shirt
    { id = 3273, chance = 10800 }, -- sabre
    { id = 2920, chance = 10300 }, -- torch
    { id = 3298, chance = 6000, count_max = 5 }, -- throwing knife
    { id = 5090, chance = 1800 }, -- treasure map
    { id = 3123, chance = 10400 }, -- worn leather boots
    { id = 5926, chance = 800 }, -- pirate backpack
    { id = 6097, chance = 1000 }, -- hook
    { id = 6098, chance = 900 }, -- eye patch
    { id = 3413, chance = 4400 }, -- battle shield
    { id = 3357, chance = 1100 }, -- plate armor
    { id = 6126, chance = 800 }, -- peg leg
    { id = 5792, chance = 500 }, -- dice
    { id = 5552, chance = 500 }, -- rum flask
  },
}
