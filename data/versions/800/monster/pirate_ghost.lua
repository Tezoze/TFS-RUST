-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate ghost.xml.
return {
  schema = 1,
  name = "pirate ghost",
  description = "a pirate ghost",
  race = "undead",
  experience = 250,
  speed = 70,
  mana_cost = 0,
  health = 275,
  max_health = 275,
  outfit = {
    look_type = 196,
    corpse = 6071,
  },
  change_target = { chance = 100, interval = 1000 },
  target_strategy = { nearest = 0, weakest = 100, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = true,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 30,
      attack = 50,
      poison_cycles = 40,
    },
    {
      name = "lifedrain",
      delay = 12,
      min = -30,
      max = -80,
      range = 7,
      effect = "redshimmer",
    },
    {
      name = "physical",
      delay = 15,
      min = 0,
      max = -65,
      range = 7,
      radius = 2,
      target = true,
      effect = "rednote",
    },
  },
  defenses = {
    armor = 20,
    defense = 25,
    spells = {
      {
        name = "healing",
        delay = 15,
        min = 24,
        max = 30,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = false,
    energy = false,
    poison = true,
    physical = true,
    outfit = false,
    life_drain = true,
    paralyze = true,
    invisible = false,
  },
  voices = {
    { text = "Yooh Ho Hooh Ho!", yell = false },
    { text = "Hell is waiting for You!", yell = false },
    { text = "It's alive!", yell = false },
    { text = "The curse! Aww the curse!", yell = false },
    { text = "You will not get my treasure!", yell = false },
  },
  loot = {
    { id = 3049, chance = 1300 }, -- stealth ring
    { id = 3031, chance = 17300, count_max = 63 }, -- gold coin
    { id = 2814, chance = 900 }, -- parchment
    { id = 3271, chance = 700 }, -- spike sword
    { id = 3566, chance = 700 }, -- red robe
  },
}
