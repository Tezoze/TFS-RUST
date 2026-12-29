-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/mammoth.xml.
return {
  schema = 1,
  name = "mammoth",
  description = "a mammoth",
  race = "blood",
  experience = 160,
  speed = 58,
  mana_cost = 500,
  health = 320,
  max_health = 320,
  outfit = {
    look_type = 199,
    corpse = 6074,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = true,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 45,
      attack = 40,
    },
  },
  defenses = {
    armor = 40,
    defense = 57,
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
  voices = {
    { text = "Troooooot!", yell = false },
    { text = "Hooooot-Toooooot!", yell = false },
    { text = "Tooooot.", yell = false },
  },
  loot = {
    { id = 3582, chance = 20200 }, -- ham
    { id = 3031, chance = 16200, count_max = 20 }, -- gold coin
  },
}
