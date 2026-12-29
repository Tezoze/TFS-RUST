-- One of the four captains of the pirates (7.8), whose trophies Ariella wants for the pirate hat. Ours of 8.60 without what came
-- after 8.0; TibiaWiki "Ron the Ripper" revision 314740: the trophy is always in the body. They come with raids/only_800/libertybaycaptains.xml.
return {
  schema = 1,
  name = "Ron the Ripper",
  description = "Ron the Ripper",
  race = "blood",
  experience = 500,
  speed = 80,
  mana_cost = 0,
  health = 1500,
  max_health = 1500,
  outfit = {
    look_type = 151,
    look_head = 95,
    look_body = 94,
    look_legs = 117,
    look_feet = 97,
    look_addons = 1,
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
    run_health = 250,
  },
  attacks = {
    {
      name = "melee",
      skill = 82,
      attack = 55,
    },
    {
      name = "physical",
      delay = 3,
      min = 0,
      max = -160,
      range = 7,
      shoot = "throwingknife",
    },
  },
  defenses = {
    armor = 35,
    defense = 50,
    spells = {
      {
        name = "healing",
        delay = 8,
        min = 50,
        max = 150,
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
  voices = {
    { text = "Muahaha!" },
  },
  loot = {
    { id = 6101, chance = 100000 }, -- Ron the Ripper's sabre
    { id = 3031, chance = 100000, count_max = 128 }, -- gold coin
    { id = 3114, chance = 81000, count_max = 2 }, -- skull
    { id = 3357, chance = 63000 }, -- plate armor
    { id = 3267, chance = 45000 }, -- dagger
    { id = 3370, chance = 18000 }, -- knight armor
    { id = 3577, chance = 18000 }, -- meat
    { id = 5926, chance = 18000 }, -- pirate backpack
    { id = 3028, chance = 9000 }, -- small diamond
  },
}
