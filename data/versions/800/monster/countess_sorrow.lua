-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "Countess Sorrow",
  description = "Countess Sorrow",
  race = "undead",
  experience = 13000,
  speed = 160,
  mana_cost = 0,
  health = 6500,
  max_health = 6500,
  outfit = {
    look_type = 241,
    look_head = 20,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6343,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = true,
    target_distance = 1,
    run_health = 540,
  },
  attacks = {
    {
      name = "melee",
      skill = 156,
      attack = 100,
      poison_cycles = 920,
    },
    {
      name = "lifedrain",
      delay = 10,
      min = -420,
      max = -980,
      range = 7,
      radius = 1,
      target = true,
      shoot = "poison",
      effect = "greenspark",
    },
    {
      name = "manadrain",
      delay = 8,
      min = -45,
      max = -90,
      radius = 3,
      target = false,
      effect = "yellowbubble",
    },
  },
  defenses = {
    armor = 25,
    defense = 20,
    spells = {
      {
        name = "healing",
        delay = 4,
        min = 415,
        max = 625,
        effect = "blueshimmer",
      },
      {
        name = "invisible",
        delay = 13,
        duration = 10000,
        effect = "poff",
      },
      {
        name = "speed",
        delay = 9,
        speed = 95,
        duration = 6000,
        effect = "redshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = true,
    outfit = true,
    life_drain = true,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "I'm so sorry ... for youuu!" },
    { text = "You won't rest in peace! Never ever!" },
    { text = "Sleep ... for eternity!" },
    { text = "Dreams can come true. As my dream of killing you." },
  },
  summons = {
    max = 3,
    { name = "Phantasm", delay = 14, max = 3 },
  },
  loot = {
    { id = 6536, chance = 100000 }, -- Countess Sorrow's frozen tear
    { id = 6499, chance = 20590 }, -- demonic essence
    { id = 3031, chance = 82350, count_max = 169 }, -- gold coin
    { id = 3035, chance = 55880, count_max = 4 }, -- platinum coin
    { id = 5944, chance = 85290 }, -- soul orb
    { id = 3567, chance = 32350 }, -- blue robe
    { id = 3312, chance = 4210 }, -- silver mace
    { id = 3557, chance = 8820 }, -- plate legs
    { id = 3084, chance = 23530 }, -- protection amulet
    { id = 3049, chance = 5880 }, -- stealth ring
    { id = 3123, chance = 47060 }, -- worn leather boots
  },
}
