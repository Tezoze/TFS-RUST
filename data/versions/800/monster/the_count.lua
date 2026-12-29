-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/the count.xml.
return {
  schema = 1,
  name = "The Count",
  description = "the Count",
  race = "undead",
  experience = 450,
  speed = 145,
  mana_cost = 0,
  health = 1250,
  max_health = 1250,
  outfit = {
    -- Ours: a vampire's. His own look and corpse came later; the 8.0 client has 266 outfits.
    look_type = 68,
    corpse = 4137,
  },
  change_target = { chance = 10, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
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
      skill = 120,
      attack = 107,
    },
    {
      name = "lifedrain",
      delay = 9,
      min = 0,
      max = -300,
      radius = 4,
      target = false,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 30,
    defense = 30,
    spells = {
      {
        name = "healing",
        delay = 25,
        min = 100,
        max = 195,
        effect = "blueshimmer",
      },
      {
        name = "invisible",
        delay = 30,
        duration = 6000,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = false,
    invisible = true,
  },
  elements = {
    physical = 80,
  },
  summons = {
    max = 1,
    { name = "Banshee", delay = 50 },
  },
  loot = {
    { id = 3031, chance = 40000, count_max = 98 }, -- gold coin
    { id = 3279, chance = 2300 }, -- war hammer
  },
}
