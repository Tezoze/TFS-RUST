-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara mantassin scout.xml.
return {
  schema = 1,
  name = "quara mantassin scout",
  description = "a quara mantassin scout",
  race = "blood",
  experience = 100,
  speed = 67,
  mana_cost = 480,
  health = 220,
  max_health = 220,
  outfit = {
    look_type = 72,
    corpse = 6064,
  },
  change_target = { chance = 20, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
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
    armor = 15,
    defense = 15,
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
    { text = "Zuerk Pachak!", yell = false },
    { text = "Shrrrr", yell = false },
  },
  loot = {
    { id = 3031, chance = 25600, count_max = 30 }, -- gold coin
    { id = 3358, chance = 5800 }, -- chain armor
    { id = 3114, chance = 10700 }, -- skull
    { id = 3049, chance = 800 }, -- stealth ring
    { id = 5895, chance = 600 }, -- fish fin
    { id = 3265, chance = 1600 }, -- two handed sword
    { id = 3029, chance = 500 }, -- small sapphire
  },
}
