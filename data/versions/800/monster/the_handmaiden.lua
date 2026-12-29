-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "The Handmaiden",
  description = "the Handmaiden",
  race = "blood",
  experience = 7500,
  speed = 185,
  mana_cost = 0,
  health = 15000,
  max_health = 15000,
  outfit = {
    look_type = 230,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6311,
  },
  change_target = { chance = 8 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 8 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 3100,
  },
  attacks = {
    {
      name = "melee",
      skill = 151,
      attack = 101,
      poison_cycles = 380,
    },
    {
      name = "manadrain",
      delay = 4,
      min = -150,
      max = -800,
      range = 7,
      effect = "blueshimmer",
    },
    {
      name = "lifedrain",
      delay = 7,
      min = 0,
      max = -1270,
      range = 1,
      effect = "redshimmer",
    },
    {
      name = "drunk",
      delay = 4,
      drunkness = 60,
      duration = 10000,
      range = 1,
    },
  },
  defenses = {
    armor = 25,
    defense = 35,
    spells = {
      {
        name = "speed",
        delay = 12,
        speed = 76,
        duration = 8000,
        effect = "redshimmer",
      },
      {
        name = "invisible",
        delay = 4,
        duration = 10000,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 2,
        min = 100,
        max = 250,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 1,
        speed = 74,
        duration = 30000,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  loot = {
    { id = 6539, chance = 100000 }, -- Handmaiden's protector
    { id = 3031, chance = 90000, count_max = 184 }, -- gold coin
    { id = 3035, chance = 50000, count_max = 5 }, -- platinum coin
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 5944, chance = 85000 }, -- soul orb
    { id = 3050, chance = 10000 }, -- power ring
    { id = 3049, chance = 10000 }, -- stealth ring
    { id = 3110, chance = 10000 }, -- piece of iron
    { id = 3116, chance = 10000 }, -- big bone
    { id = 3554, chance = 10000 }, -- steel boots
    { id = 3567, chance = 10000 }, -- blue robe
  },
}
