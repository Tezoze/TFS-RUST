-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/annihilon.xml.
return {
  schema = 1,
  name = "Annihilon",
  description = "Annihilon",
  race = "fire",
  experience = 15000,
  speed = 108,
  mana_cost = 0,
  health = 46500,
  max_health = 46500,
  outfit = {
    look_type = 12,
    look_head = 19,
    look_body = 104,
    look_legs = 96,
    look_feet = 96,
    corpse = 8721,
  },
  change_target = { chance = 5, interval = 1000 },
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
    run_health = 200,
  },
  attacks = {
    {
      name = "melee",
      skill = 185,
      attack = 175,
    },
    {
      name = "physical",
      delay = 11,
      min = 0,
      max = -600,
      length = 8,
      spread = 0,
      effect = "mortarea",
    },
    {
      name = "physical",
      delay = 15,
      min = -200,
      max = -700,
      radius = 4,
      target = false,
      effect = "poff",
    },
    {
      name = "physical",
      delay = 18,
      min = -50,
      max = -255,
      radius = 5,
      target = true,
      effect = "groundshaker",
    },
    {
      name = "fire",
      delay = 15,
      min = -50,
      max = -600,
      radius = 6,
      target = true,
      effect = "firearea",
      shoot = "fire",
    },
  },
  defenses = {
    armor = 60,
    defense = 55,
    spells = {
      {
        name = "healing",
        delay = 14,
        min = 400,
        max = 900,
        effect = "greenshimmer",
      },
      {
        name = "speed",
        delay = 4,
        duration = 7000,
        speed = 142,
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
    paralyze = false,
    invisible = true,
  },
  elements = {
    energy = 5,
  },
  voices = {
    { text = "Flee as long as you can!", yell = false },
    { text = "Annihilon's might will crush you all!", yell = false },
    { text = "I am coming for you!", yell = false },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 100 }, -- gold coin
    { id = 3340, chance = 28300 }, -- heavy mace
    { id = 7368, chance = 23000, count_max = 50 }, -- assassin star
    { id = 3041, chance = 23000 }, -- blue gem
    { id = 3010, chance = 23000 }, -- emerald bangle
    { id = 3037, chance = 22500 }, -- yellow gem
    { id = 6528, chance = 21600, count_max = 46 }, -- infernal bolt
    { id = 3315, chance = 21200 }, -- guardian halberd
    { id = 3269, chance = 20800 }, -- halberd
    { id = 3039, chance = 20800 }, -- red gem
    { id = 7439, chance = 19900 }, -- berserk potion
    { id = 3035, chance = 19000, count_max = 30 }, -- platinum coin
    { id = 3450, chance = 19000, count_max = 99 }, -- power bolt
    { id = 5944, chance = 18500, count_max = 5 }, -- soul orb
    { id = 3036, chance = 17700 }, -- violet gem
    { id = 7366, chance = 16800, count_max = 70 }, -- viper star
    { id = 3038, chance = 15900 }, -- green gem
    { id = 7440, chance = 15400 }, -- mastermind potion
    { id = 7421, chance = 13700 }, -- onyx flail
    { id = 3419, chance = 13200 }, -- crown shield
    { id = 5954, chance = 12800, count_max = 2 }, -- demon horn
    { id = 3428, chance = 10100 }, -- tower shield
    { id = 7387, chance = 7500 }, -- diamond sceptre
    { id = 3415, chance = 7500 }, -- guardian shield
    { id = 3414, chance = 3900 }, -- mastermind shield
    { id = 3420, chance = 3500 }, -- demon shield
    { id = 7431, chance = 1700 }, -- demonbone
  },
}
