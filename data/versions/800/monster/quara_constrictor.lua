-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara constrictor.xml.
return {
  schema = 1,
  name = "quara constrictor",
  description = "a quara constrictor",
  race = "blood",
  experience = 250,
  speed = 130,
  mana_cost = 670,
  health = 450,
  max_health = 450,
  outfit = {
    look_type = 46,
    corpse = 6065,
  },
  change_target = { chance = 20, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 50,
      attack = 50,
      poison_cycles = 20,
    },
    {
      name = "lifedrain",
      delay = 11,
      min = -50,
      max = -90,
      radius = 3,
      target = false,
      effect = "blackspark",
    },
    {
      name = "lifedrain",
      delay = 12,
      min = -40,
      max = -70,
      range = 7,
      radius = 4,
      target = false,
      effect = "redshimmer",
    },
    {
      name = "energycondition",
      delay = 10,
      min = -75,
      max = -75,
      range = 1,
      cycle = 80,
      target = true,
      shoot = "energy",
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = false,
  },
  voices = {
    { text = "Gaaahhh!", yell = false },
    { text = "Gluh! Gluh!", yell = false },
    { text = "Tssss!", yell = false },
    { text = "Boohaa!", yell = false },
  },
  loot = {
    { id = 3031, chance = 29000, count_max = 100 }, -- gold coin
    { id = 3285, chance = 5500 }, -- longsword
    { id = 3033, chance = 700 }, -- small amethyst
    { id = 3354, chance = 10400 }, -- brass helmet
    { id = 3359, chance = 2500 }, -- brass armor
    { id = 3581, chance = 5400 }, -- shrimp
    { id = 5895, chance = 1000 }, -- fish fin
    { id = 3294, chance = 7000 }, -- short sword
  },
}
