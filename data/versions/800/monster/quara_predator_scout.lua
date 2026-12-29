-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara predator scout.xml.
return {
  schema = 1,
  name = "quara predator scout",
  description = "a quara predator scout",
  race = "blood",
  experience = 400,
  speed = 72,
  mana_cost = 0,
  health = 890,
  max_health = 890,
  outfit = {
    look_type = 20,
    corpse = 6067,
  },
  change_target = { chance = 0, interval = 1000 },
  target_strategy = { nearest = 50, weakest = 15, most_damage = 15, random = 20 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 95,
    },
  },
  defenses = {
    armor = 20,
    defense = 29,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "Gnarrr!", yell = false },
  },
  loot = {
    { id = 3031, chance = 24200, count_max = 42 }, -- gold coin
    { id = 3111, chance = 10100 }, -- fishbone
    { id = 3275, chance = 4300 }, -- double axe
    { id = 3377, chance = 5500 }, -- scale armor
    { id = 3028, chance = 900 }, -- small diamond
    { id = 5895, chance = 900 }, -- fish fin
  },
}
