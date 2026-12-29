-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/790/wyvern.xml.
return {
  schema = 1,
  name = "wyvern",
  description = "a wyvern",
  race = "blood",
  experience = 515,
  speed = 50,
  mana_cost = 0,
  health = 795,
  max_health = 795,
  outfit = {
    look_type = 239,
    corpse = 6301,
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
    run_health = 300,
  },
  attacks = {
    {
      name = "melee",
      skill = 50,
      attack = 40,
      poison_cycles = 480,
    },
    {
      name = "poisoncondition",
      delay = 15,
      min = -240,
      max = -240,
      length = 8,
      spread = 3,
      cycle = 450,
      effect = "poison",
    },
    {
      name = "drunk",
      delay = 10,
      length = 3,
      spread = 2,
      duration = 5000,
      effect = "rednote",
    },
  },
  defenses = {
    armor = 25,
    defense = 25,
    spells = {
      {
        name = "healing",
        delay = 15,
        min = 45,
        max = 65,
        effect = "blueshimmer",
      },
      {
        name = "speed",
        delay = 15,
        duration = 5000,
        speed = 85,
        effect = "greenshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "Shriiiek", yell = true },
  },
  loot = {
    { id = 3031, chance = 100000, count_max = 90 }, -- gold coin
    { id = 3583, chance = 60500, count_max = 3 }, -- dragon ham
    { id = 3450, chance = 3400, count_max = 2 }, -- power bolt
    { id = 3029, chance = 5000 }, -- small sapphire
    { id = 3071, chance = 800 }, -- wand of inferno
    { id = 3010, chance = 500 }, -- emerald bangle
  },
}
