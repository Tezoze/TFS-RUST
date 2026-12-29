-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "Dracola",
  description = "Dracola",
  race = "undead",
  experience = 11000,
  speed = 145,
  mana_cost = 0,
  health = 16200,
  max_health = 16200,
  outfit = {
    look_type = 231,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6306,
  },
  change_target = { chance = 5 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 5 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 1600,
  },
  attacks = {
    {
      name = "melee",
      skill = 141,
      attack = 94,
    },
    {
      name = "lifedrain",
      delay = 8,
      min = -800,
      max = -1000,
      length = 8,
      spread = 3,
      effect = "greenshimmer",
    },
    {
      name = "poison",
      delay = 5,
      min = -120,
      max = -750,
      range = 7,
      radius = 4,
      target = true,
      shoot = "poison",
      effect = "poison",
    },
    {
      name = "physical",
      delay = 5,
      min = -300,
      max = -870,
      range = 7,
      radius = 4,
      target = true,
      shoot = "fire",
      effect = "redspark",
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -750,
      range = 7,
      shoot = "death",
      effect = "mortarea",
    },
    {
      name = "poison",
      delay = 2,
      min = -50,
      max = -175,
      range = 7,
      radius = 4,
      target = true,
      shoot = "poison",
      effect = "poison",
    },
    {
      name = "manadrain",
      delay = 10,
      min = -100,
      max = -200,
      range = 7,
    },
  },
  defenses = {
    armor = 40,
    defense = 39,
    spells = {
      {
        name = "healing",
        delay = 20,
        min = 500,
        max = 1000,
        effect = "blueshimmer",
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
  voices = {
    { text = "Your new name is breakfast.", yell = true },
    { text = "I'm bad to the bone.", yell = true },
    { text = "DEATH CAN'T STOP MY HUNGER!", yell = true },
  },
  loot = {
    { id = 5944, chance = 100000 }, -- soul orb
    { id = 5741, chance = 9000 }, -- skull helmet
    { id = 7420, chance = 3000 }, -- reaper's axe
    { id = 3061, chance = 12000 }, -- life crystal
    { id = 5925, chance = 5000, count_max = 3 }, -- hardened bone
    { id = 6299, chance = 14000 }, -- death ring
    { id = 3383, chance = 29000 }, -- dark armor
    { id = 3031, chance = 29000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 29000, count_max = 100 }, -- gold coin
    { id = 3035, chance = 20000, count_max = 8 }, -- platinum coin
    { id = 6499, chance = 6000, count_max = 4 }, -- demonic essence
    { id = 6546, chance = 100000 }, -- Dracola's eye
  },
}
