-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara mantassin.xml.
return {
  schema = 1,
  name = "quara mantassin",
  description = "a quara mantassin",
  race = "blood",
  experience = 400,
  speed = 130,
  mana_cost = 480,
  health = 800,
  max_health = 800,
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
    run_health = 40,
  },
  attacks = {
    {
      name = "melee",
      skill = 60,
      attack = 40,
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
    spells = {
      {
        name = "invisible",
        delay = 25,
        duration = 2000,
        effect = "redshimmer",
      },
      {
        name = "speed",
        delay = 10,
        duration = 5000,
        speed = 65,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = false,
    invisible = false,
  },
  voices = {
    { text = "Zuerk Pachak!", yell = false },
    { text = "Shrrrr", yell = false },
  },
  loot = {
    { id = 3581, chance = 5600 }, -- shrimp
    { id = 3031, chance = 27100, count_max = 100 }, -- gold coin
    { id = 3031, chance = 27100, count_max = 30 }, -- gold coin
    { id = 3265, chance = 10200 }, -- two handed sword
    { id = 3114, chance = 5500 }, -- skull
    { id = 3565, chance = 10200 }, -- cape
    { id = 3049, chance = 1500 }, -- stealth ring
    { id = 5895, chance = 1000 }, -- fish fin
    { id = 3029, chance = 900 }, -- small sapphire
    { id = 3269, chance = 4000 }, -- halberd
    { id = 3373, chance = 600 }, -- strange helmet
    { id = 3567, chance = 600 }, -- blue robe
  },
}
