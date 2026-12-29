-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/zugurosh.xml.
return {
  schema = 1,
  name = "Zugurosh",
  description = "Zugurosh",
  race = "fire",
  experience = 10000,
  speed = 97,
  mana_cost = 0,
  health = 90500,
  max_health = 90500,
  outfit = {
    look_type = 12,
    look_head = 2,
    look_body = 35,
    look_legs = 57,
    look_feet = 91,
    corpse = 8721,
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
    run_health = 4500,
  },
  attacks = {
    {
      name = "melee",
      skill = 120,
      attack = 110,
    },
    {
      name = "lifedrain",
      delay = 10,
      min = 0,
      max = -500,
      range = 4,
      target = true,
      effect = "redshimmer",
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -500,
      length = 7,
      spread = 0,
      effect = "mortarea",
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -100,
      radius = 4,
      target = false,
      effect = "poff",
    },
    {
      name = "firecondition",
      delay = 20,
      min = -10,
      max = -10,
      radius = 4,
      cycle = 70,
      target = true,
      effect = "explosion",
    },
    {
      name = "manadrain",
      delay = 13,
      min = -60,
      max = -200,
      radius = 5,
      target = false,
      effect = "redshimmer",
    },
  },
  defenses = {
    armor = 45,
    defense = 55,
    spells = {
      {
        name = "healing",
        delay = 50,
        min = 40,
        max = 60,
        effect = "greenshimmer",
      },
      {
        name = "healing",
        delay = 50,
        min = 400,
        max = 600,
        effect = "greenshimmer",
      },
      {
        name = "invisible",
        delay = 5,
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
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  elements = {
    physical = 50,
    fire = 70,
    energy = 80,
    earth = 60,
  },
  voices = {
    { text = "You will run out of resources soon enough!", yell = true },
    { text = "One little mistake and you're all are mine!", yell = false },
    { text = "I sense your strength fading!", yell = false },
    { text = "I know you will show a weakness!", yell = false },
    { text = "Your fear will make you prone to mistakes!", yell = false },
  },
  loot = {
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 3031, chance = 100000, count_max = 194 }, -- gold coin
    { id = 3035, chance = 21000, count_max = 30 }, -- platinum coin
    { id = 6104, chance = 21000 }, -- jewel case
    { id = 5944, chance = 21000, count_max = 10 }, -- soul orb
    { id = 3034, chance = 18000, count_max = 30 }, -- talon
    { id = 5911, chance = 17000, count_max = 10 }, -- red piece of cloth
    { id = 3017, chance = 17000 }, -- silver brooch
    { id = 5912, chance = 15000, count_max = 10 }, -- blue piece of cloth
    { id = 5909, chance = 15000, count_max = 10 }, -- white piece of cloth
    { id = 5910, chance = 14000, count_max = 10 }, -- green piece of cloth
    { id = 5914, chance = 14000, count_max = 10 }, -- yellow piece of cloth
    { id = 5913, chance = 12000, count_max = 10 }, -- brown piece of cloth
    { id = 5954, chance = 9700, count_max = 2 }, -- demon horn
    { id = 3079, chance = 8700 }, -- boots of haste
    { id = 3057, chance = 6000 }, -- amulet of loss
    { id = 3554, chance = 4500 }, -- steel boots
    { id = 3555, chance = 1500 }, -- golden boots
  },
}
