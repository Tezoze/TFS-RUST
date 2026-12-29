-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/toad.xml.
return {
  schema = 1,
  name = "toad",
  description = "a toad",
  race = "blood",
  experience = 60,
  speed = 52,
  mana_cost = 400,
  health = 135,
  max_health = 135,
  outfit = {
    look_type = 222,
    corpse = 6077,
  },
  change_target = { chance = 0, interval = 1000 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = false,
    pushable = true,
    convinceable = true,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 20,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 15,
      poison_cycles = 20,
    },
    {
      name = "physical",
      delay = 10,
      min = -8,
      max = -17,
      range = 7,
      shoot = "poison",
    },
  },
  defenses = {
    armor = 12,
    defense = 10,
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
  voices = {
    { text = "Ribbit, ribbit!", yell = false },
    { text = "Ribbit!", yell = false },
  },
  loot = {
    { id = 3031, chance = 25600, count_max = 20 }, -- gold coin
    { id = 3578, chance = 21800 }, -- fish
    { id = 3279, chance = 700 }, -- war hammer
    { id = 3286, chance = 2300 }, -- mace
  },
}
