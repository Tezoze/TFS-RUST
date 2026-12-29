-- One of the four captains of the pirates (7.8), whose trophies Ariella wants for the pirate hat. Ours of 8.60 without what came
-- after 8.0; TibiaWiki "Lethal Lissy" revision 317319: the trophy is always in the body. They come with raids/only_800/libertybaycaptains.xml.
return {
  schema = 1,
  name = "Lethal Lissy",
  description = "Lethal Lissy",
  race = "blood",
  experience = 500,
  speed = 80,
  mana_cost = 0,
  health = 1450,
  max_health = 1450,
  outfit = {
    look_type = 155,
    look_head = 77,
    look_body = 0,
    look_legs = 76,
    look_feet = 132,
    look_addons = 3,
    corpse = 6081,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 82,
      attack = 35,
    },
  },
  defenses = {
    armor = 35,
    defense = 50,
    spells = {
      {
        name = "healing",
        delay = 5,
        min = 200,
        max = 250,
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
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  summons = {
    max = 4,
    { name = "Pirate Cutthroat", delay = 2, max = 4 },
  },
  loot = {
    { id = 3028, chance = 12500 }, -- small diamond
    { id = 3577, chance = 18750, count_max = 3 }, -- meat
    { id = 3031, chance = 50000, count_max = 60 }, -- gold coin
    { id = 3031, chance = 50000, count_max = 61 }, -- gold coin
    { id = 3114, chance = 81250, count_max = 2 }, -- skull
    { id = 5926, chance = 6250 }, -- pirate backpack
    { id = 3357, chance = 56250 }, -- plate armor
    { id = 3370, chance = 12500 }, -- knight armor
    { id = 6100, chance = 100000 }, -- Lethal Lissy's shirt
  },
}
