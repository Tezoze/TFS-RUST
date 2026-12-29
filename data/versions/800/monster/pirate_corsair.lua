-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate corsair.xml.
return {
  schema = 1,
  name = "pirate corsair",
  description = "a pirate corsair",
  race = "blood",
  experience = 350,
  speed = 75,
  mana_cost = 775,
  health = 675,
  max_health = 675,
  outfit = {
    look_type = 98,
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
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 75,
      attack = 40,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -150,
      range = 7,
      shoot = "throwingstar",
    },
    {
      name = "physical",
      delay = 20,
      min = 0,
      max = 0,
      target = false,
      effect = "rednote",
    },
  },
  defenses = {
    armor = 25,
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
    { text = "Give up!", yell = false },
    { text = "Hiyaa!", yell = false },
    { text = "Plundeeeeer!", yell = false },
  },
  loot = {
    { id = 3287, chance = 5100, count_max = 12 }, -- throwing star
    { id = 5552, chance = 600 }, -- rum flask
    { id = 3031, chance = 17800, count_max = 83 }, -- gold coin
    { id = 3273, chance = 10500 }, -- sabre
    { id = 3421, chance = 1800 }, -- dark shield
    { id = 6126, chance = 1000 }, -- peg leg
    { id = 5461, chance = 900 }, -- pirate boots
    { id = 6097, chance = 1300 }, -- hook
    { id = 3383, chance = 2500 }, -- dark armor
    { id = 5926, chance = 1200 }, -- pirate backpack
    { id = 6098, chance = 600 }, -- eye patch
    { id = 6096, chance = 1200 }, -- pirate hat
    { id = 5813, chance = 600 }, -- skull candle
  },
}
