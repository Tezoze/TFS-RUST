-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/juggernaut.xml.
return {
  schema = 1,
  name = "juggernaut",
  description = "a juggernaut",
  race = "blood",
  experience = 6500,
  speed = 145,
  mana_cost = 0,
  health = 20000,
  max_health = 20000,
  outfit = {
    look_type = 244,
    corpse = 6335,
  },
  change_target = { chance = 10, interval = 1000 },
  target_strategy = { nearest = 70, weakest = 10, most_damage = 10, random = 10 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = true,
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
      skill = 200,
      attack = 140,
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -780,
      range = 7,
      shoot = "largerock",
    },
  },
  defenses = {
    armor = 60,
    defense = 60,
    spells = {
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 72,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 15,
        min = 400,
        max = 900,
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
  voices = {
    { text = "RAAARRR!", yell = false },
    { text = "GRRRRRR!", yell = false },
    { text = "WAHHHH!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3035, chance = 100000, count_max = 15 }, -- platinum coin
    { id = 3582, chance = 60000, count_max = 8 }, -- ham
    { id = 5944, chance = 33300 }, -- soul orb
    { id = 6558, chance = 25000, count_max = 4 }, -- concentrated demonic blood
    { id = 3030, chance = 20000, count_max = 4 }, -- small ruby
    { id = 3032, chance = 20000, count_max = 5 }, -- small emerald
    { id = 3039, chance = 13800 }, -- red gem
    { id = 3036, chance = 800 }, -- violet gem
    { id = 3019, chance = 500 }, -- demonbone amulet
    { id = 3360, chance = 500 }, -- golden armor
    { id = 3038, chance = 800 }, -- green gem
    { id = 3481, chance = 200 }, -- closed trap
    { id = 3370, chance = 4900 }, -- knight armor
    { id = 3414, chance = 800 }, -- mastermind shield
    { id = 3322, chance = 9000 }, -- dragon hammer
    { id = 3364, chance = 500 }, -- golden legs
    { id = 3113, chance = 600 }, -- broken pottery
    { id = 3340, chance = 400 }, -- heavy mace
    { id = 3342, chance = 400 }, -- war axe
    { id = 7413, chance = 2000 }, -- titan axe
  },
}
