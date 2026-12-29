-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/chakoya tribewarden.xml.
return {
  schema = 1,
  name = "chakoya tribewarden",
  description = "a chakoya tribewarden",
  race = "blood",
  experience = 40,
  speed = 57,
  mana_cost = 305,
  health = 68,
  max_health = 68,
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
    convinceable = true,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 20,
      attack = 20,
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
    fire = 75,
    energy = 115,
  },
  voices = {
    { text = "Quisavu tukavi!", yell = false },
    { text = "Si siyoqua jamjam!", yell = false },
    { text = "Achuq! jinuma!", yell = false },
    { text = "Si ji jusipa!", yell = false },
  },
  loot = {
    { id = 3031, chance = 60000, count_max = 30 }, -- gold coin
    { id = 3578, chance = 20000 }, -- fish
    { id = 3441, chance = 1000 }, -- bone shield
    { id = 7381, chance = 300 }, -- mammoth whopper
    { id = 7158, chance = 100 }, -- rainbow trout
    { id = 7159, chance = 100 }, -- green perch
    { id = 3580, chance = 100 }, -- fish
    { id = 3294, chance = 4600 }, -- short sword
  },
}
