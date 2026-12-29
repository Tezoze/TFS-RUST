-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/quara constrictor scout.xml.
return {
  schema = 1,
  name = "quara constrictor scout",
  description = "a quara constrictor scout",
  race = "undead",
  experience = 250,
  speed = 72,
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
      skill = 55,
      attack = 40,
    },
    {
      name = "lifedrain",
      delay = 15,
      min = 0,
      max = -80,
      radius = 3,
      target = false,
      effect = "blackspark",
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
    life_drain = false,
    paralyze = false,
    invisible = false,
  },
  loot = {
    { id = 3031, chance = 24700, count_max = 40 }, -- gold coin
    { id = 3354, chance = 9500 }, -- brass helmet
    { id = 3285, chance = 5700 }, -- longsword
    { id = 3359, chance = 2300 }, -- brass armor
    { id = 5895, chance = 1000 }, -- fish fin
    { id = 3033, chance = 900 }, -- small amethyst
  },
}
