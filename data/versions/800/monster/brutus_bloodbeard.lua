-- One of the four captains of the pirates (7.8), whose trophies Ariella wants for the pirate hat. Ours of 8.60 without what came
-- after 8.0; TibiaWiki "Brutus Bloodbeard" revision 301557: the trophy is always in the body. They come with raids/only_800/libertybaycaptains.xml.
return {
  schema = 1,
  name = "Brutus Bloodbeard",
  description = "Brutus Bloodbeard",
  race = "blood",
  experience = 795,
  speed = 80,
  mana_cost = 0,
  health = 1555,
  max_health = 1555,
  outfit = {
    look_type = 98,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6080,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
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
      skill = 67,
      attack = 45,
    },
    {
      name = "physical",
      delay = 5,
      min = 0,
      max = -175,
      range = 7,
      shoot = "throwingstar",
    },
  },
  defenses = {
    armor = 35,
    defense = 50,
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
  loot = {
    { id = 6099, chance = 100000 }, -- Brutus Bloodbeard's hat
    { id = 3031, chance = 100000, count_max = 200 }, -- gold coin
    { id = 3114, chance = 75000, count_max = 2 }, -- skull
    { id = 3267, chance = 25000 }, -- dagger
    { id = 3370, chance = 25000 }, -- knight armor
    { id = 3577, chance = 25000 }, -- meat
    { id = 3357, chance = 25000 }, -- plate armor
  },
}
