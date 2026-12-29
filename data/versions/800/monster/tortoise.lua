-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/tortoise.xml.
return {
  schema = 1,
  name = "tortoise",
  description = "a tortoise",
  race = "blood",
  experience = 90,
  speed = 50,
  mana_cost = 445,
  health = 185,
  max_health = 185,
  outfit = {
    look_type = 197,
    corpse = 6072,
  },
  change_target = { chance = 0, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = true,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 40,
      attack = 20,
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = false,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = false,
  },
  loot = {
    { id = 3031, chance = 30900, count_max = 30 }, -- gold coin
    { id = 6131, chance = 700 }, -- tortoise shield
    { id = 5678, chance = 1100, count_max = 2 }, -- tortoise egg
    { id = 3578, chance = 5600 }, -- fish
    { id = 3410, chance = 3600 }, -- plate shield
    { id = 3305, chance = 1300 }, -- battle hammer
    { id = 5899, chance = 1400 }, -- turtle shell
  },
}
