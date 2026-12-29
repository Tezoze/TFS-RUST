-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/barbarian bloodwalker.xml.
return {
  schema = 1,
  name = "barbarian bloodwalker",
  description = "a barbarian bloodwalker",
  race = "blood",
  experience = 195,
  speed = 65,
  mana_cost = 590,
  health = 305,
  max_health = 305,
  outfit = {
    look_type = 255,
    look_head = 114,
    look_body = 132,
    look_legs = 132,
    look_feet = 132,
    corpse = 6080,
  },
  change_target = { chance = 5, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
    pushable = false,
    convinceable = true,
    can_push_items = true,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 50,
      attack = 80,
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 68,
        effect = "redshimmer",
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
    paralyze = false,
    invisible = false,
  },
  elements = {
    physical = 95,
    energy = 90,
    earth = 105,
  },
  voices = {
    { text = "YAAAHEEE!", yell = false },
    { text = "SLAUGHTER!", yell = false },
    { text = "CARNAGE!", yell = false },
    { text = "You can run but you can't hide", yell = false },
  },
  loot = {
    { id = 3031, chance = 50000, count_max = 12 }, -- gold coin
    { id = 3582, chance = 4900 }, -- ham
    { id = 2914, chance = 8200 }, -- lamp
    { id = 3269, chance = 6700 }, -- halberd
    { id = 3352, chance = 10400 }, -- chain helmet
    { id = 3266, chance = 6000 }, -- battle axe
    { id = 3358, chance = 10200 }, -- chain armor
    { id = 5911, chance = 500 }, -- red piece of cloth
    { id = 3344, chance = 300 }, -- beastslayer axe
    { id = 7457, chance = 100 }, -- fur boots
    { id = 7290, chance = 200 }, -- shard
  },
}
