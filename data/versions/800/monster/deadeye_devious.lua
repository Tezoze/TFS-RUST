-- One of the four captains of the pirates (7.8), whose trophies Ariella wants for the pirate hat. Ours of 8.60 without what came
-- after 8.0; TibiaWiki "Deadeye Devious" revision 302491: the trophy is always in the body. They come with raids/only_800/libertybaycaptains.xml.
return {
  schema = 1,
  name = "Deadeye Devious",
  description = "Deadeye Devious",
  race = "blood",
  experience = 750,
  speed = 110,
  mana_cost = 0,
  health = 1450,
  max_health = 1450,
  outfit = {
    look_type = 151,
    look_head = 115,
    look_body = 76,
    look_legs = 35,
    look_feet = 117,
    look_addons = 2,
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
    target_distance = 3,
    run_health = 150,
  },
  attacks = {
    {
      name = "melee",
      skill = 63,
      attack = 42,
    },
    {
      name = "physical",
      delay = 3,
      min = 0,
      max = -350,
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
    { text = "Let's kill 'em" },
    { text = "Arrrgh!" },
    { text = "You'll never take me alive!" },
    { text = "You won't get me alive!" },
    { text = "§%§&§! #*$§$!!" },
  },
  loot = {
    { id = 6102, chance = 100000 }, -- Deadeye Devious' eye patch
    { id = 3031, chance = 100000, count_max = 140 }, -- gold coin
    { id = 3114, chance = 85000, count_max = 2 }, -- skull
    { id = 3357, chance = 78000 }, -- plate armor
    { id = 3577, chance = 42000, count_max = 3 }, -- meat
    { id = 3370, chance = 28000 }, -- knight armor
    { id = 3267, chance = 21000 }, -- dagger
    { id = 3028, chance = 14000 }, -- small diamond
    { id = 3275, chance = 7000 }, -- double axe
    { id = 5926, chance = 7000 }, -- pirate backpack
  },
}
