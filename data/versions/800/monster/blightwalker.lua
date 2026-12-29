-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/blightwalker.xml.
return {
  schema = 1,
  name = "blightwalker",
  description = "a blightwalker",
  race = "undead",
  experience = 5850,
  speed = 125,
  mana_cost = 0,
  health = 8900,
  max_health = 8900,
  outfit = {
    look_type = 246,
    corpse = 6353,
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
    run_health = 800,
  },
  attacks = {
    {
      name = "melee",
      skill = 100,
      attack = 90,
    },
    {
      name = "poison",
      delay = 20,
      min = -220,
      max = -405,
      range = 7,
      target = true,
      shoot = "poison",
    },
    {
      name = "lifedrain",
      delay = 15,
      min = -65,
      max = -135,
      radius = 4,
      target = false,
      effect = "greenshimmer",
    },
    {
      name = "drunk",
      delay = 10,
      radius = 3,
      duration = 5000,
      target = false,
      effect = "greenspark",
    },
    {
      name = "speed",
      delay = 15,
      range = 7,
      duration = 30000,
      speed = -100,
      shoot = "poison",
    },
  },
  defenses = {
    armor = 50,
    defense = 50,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "I can see you decaying!", yell = false },
    { text = "Let me taste your mortality!", yell = false },
    { text = "Your lifeforce is waning!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 197 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 5 }, -- platinum coin
    { id = 3605, chance = 50000 }, -- bunch of wheat
    { id = 3147, chance = 26200, count_max = 2 }, -- blank rune
    { id = 5944, chance = 23700 }, -- soul orb
    { id = 3067, chance = 10000 }, -- tempest rod
    { id = 3453, chance = 3000 }, -- scythe
    { id = 3083, chance = 2000 }, -- garlic necklace
    { id = 3063, chance = 1800 }, -- gold ring
    { id = 3324, chance = 1500 }, -- skull staff
    { id = 6299, chance = 1400 }, -- death ring
    { id = 3306, chance = 300 }, -- golden sickle
    { id = 3057, chance = 100 }, -- amulet of loss
  },
}
