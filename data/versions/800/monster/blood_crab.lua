-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/blood crab.xml.
return {
  schema = 1,
  name = "blood crab",
  description = "a blood crab",
  race = "blood",
  experience = 160,
  speed = 50,
  mana_cost = 505,
  health = 290,
  max_health = 290,
  outfit = {
    look_type = 200,
    corpse = 6075,
  },
  change_target = { chance = 50, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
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
      skill = 100,
      attack = 20,
    },
  },
  defenses = {
    armor = 10,
    defense = 15,
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = false,
  },
  loot = {
    { id = 3358, chance = 5500 }, -- chain armor
    { id = 3372, chance = 2200 }, -- brass legs
    { id = 3031, chance = 31000, count_max = 20 }, -- gold coin
    { id = 3578, chance = 10700 }, -- fish
    { id = 3026, chance = 1000 }, -- white pearl
  },
}
