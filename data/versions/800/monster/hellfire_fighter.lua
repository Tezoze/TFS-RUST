-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/hellfire fighter.xml.
return {
  schema = 1,
  name = "hellfire fighter",
  description = "a hellfire fighter",
  race = "fire",
  experience = 3900,
  speed = 110,
  mana_cost = 0,
  health = 3800,
  max_health = 3800,
  outfit = {
    look_type = 243,
    corpse = 6323,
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
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 120,
      attack = 80,
    },
    {
      name = "firefield",
      delay = 10,
      range = 7,
      radius = 3,
      target = false,
    },
    {
      name = "fire",
      delay = 10,
      min = -392,
      max = -1500,
      length = 8,
      spread = 0,
      target = false,
      effect = "firearea",
    },
    {
      name = "fire",
      delay = 15,
      min = -60,
      max = -330,
      range = 7,
      radius = 3,
      target = false,
      effect = "fire",
    },
  },
  defenses = {
    armor = 35,
    defense = 35,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 246 }, -- gold coin
    { id = 3124, chance = 50000 }, -- burnt scroll
    { id = 3147, chance = 30000, count_max = 2 }, -- blank rune
    { id = 5944, chance = 12000 }, -- soul orb
    { id = 3071, chance = 9500 }, -- wand of inferno
    { id = 3280, chance = 4300 }, -- fire sword
    { id = 3010, chance = 2200 }, -- emerald bangle
    { id = 3028, chance = 1400 }, -- small diamond
    { id = 3035, chance = 1000 }, -- platinum coin
    { id = 3320, chance = 400 }, -- fire axe
    { id = 3019, chance = 200 }, -- demonbone amulet
  },
}
