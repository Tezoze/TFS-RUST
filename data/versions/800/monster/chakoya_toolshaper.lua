-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/chakoya toolshaper.xml.
return {
  schema = 1,
  name = "chakoya toolshaper",
  description = "a chakoya toolshaper",
  race = "blood",
  experience = 40,
  speed = 57,
  mana_cost = 0,
  health = 80,
  max_health = 80,
  outfit = {
    look_type = 259,
    corpse = 7320,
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
      skill = 25,
      attack = 20,
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -45,
      range = 7,
      radius = 3,
      target = true,
      shoot = "smallstone",
    },
  },
  defenses = {
    armor = 10,
    defense = 10,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = false,
  },
  elements = {
    fire = 60,
    energy = 115,
  },
  voices = {
    { text = "Chikuva!!", yell = false },
    { text = "Jinuma jamjam!", yell = false },
    { text = "Suvituka siq chuqua!", yell = false },
    { text = "Kiyosa sipaju!", yell = false },
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 20 }, -- gold coin
    { id = 3578, chance = 25000, count_max = 2 }, -- fish
    { id = 3286, chance = 4000 }, -- mace
    { id = 3456, chance = 900 }, -- pick
    { id = 3441, chance = 800 }, -- bone shield
    { id = 7381, chance = 100 }, -- mammoth whopper
    { id = 7441, chance = 400 }, -- ice cube
    { id = 7159, chance = 100 }, -- green perch
    { id = 3580, chance = 100 }, -- fish
    { id = 7158, chance = 100 }, -- rainbow trout
  },
}
