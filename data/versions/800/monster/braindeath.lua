-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/braindeath.xml.
return {
  schema = 1,
  name = "braindeath",
  description = "a braindeath",
  race = "undead",
  experience = 895,
  speed = 65,
  mana_cost = 0,
  health = 1225,
  max_health = 1225,
  outfit = {
    look_type = 256,
    corpse = 7256,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 4,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 50,
    },
    {
      name = "energy",
      delay = 10,
      min = -93,
      max = -170,
      range = 7,
      shoot = "energy",
    },
    {
      name = "fire",
      delay = 10,
      min = -75,
      max = -125,
      range = 7,
      shoot = "fire",
    },
    {
      name = "physical",
      delay = 10,
      min = -85,
      max = -170,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "poison",
      delay = 10,
      min = -65,
      max = -125,
      range = 7,
      shoot = "poison",
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -75,
      max = -85,
      range = 7,
      effect = "redshimmer",
    },
    {
      name = "manadrain",
      delay = 10,
      min = 0,
      max = -155,
      range = 7,
    },
  },
  defenses = {
    armor = 20,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 15,
        min = 150,
        max = 200,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 74,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  elements = {
    physical = 90,
    energy = 90,
    fire = 115,
  },
  voices = {
    { text = "You have disturbed my thoughts!", yell = false },
    { text = "Let me turn you into something more useful!", yell = false },
    { text = "Let me taste your brain!", yell = false },
    { text = "You will be punished!", yell = false },
  },
  summons = {
    max = 2,
    { name = "Vampire", delay = 10 },
  },
  loot = {
    { id = 3031, chance = 55000, count_max = 89 }, -- gold coin
    { id = 7364, chance = 9000, count_max = 4 }, -- sniper arrow
    { id = 648, chance = 600 }, -- lava
    { id = 3338, chance = 8000 }, -- bone sword
    { id = 3311, chance = 2000 }, -- clerical mace
    { id = 3409, chance = 6000 }, -- steel shield
    { id = 5898, chance = 3300 }, -- beholder's eye
    { id = 7407, chance = 1500 }, -- haunted blade
    { id = 3418, chance = 700 }, -- beholder shield
    { id = 7452, chance = 900 }, -- spiked squelcher
    { id = 3408, chance = 100 }, -- beholder helmet
  },
}
