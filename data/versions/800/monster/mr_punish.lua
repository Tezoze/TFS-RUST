-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "Mr. Punish",
  description = "Mr. Punish",
  race = "undead",
  experience = 9000,
  speed = 195,
  mana_cost = 0,
  health = 22000,
  max_health = 22000,
  outfit = {
    look_type = 234,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6330,
  },
  change_target = { chance = 5 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 5 },
  flags = {
    hostile = true,
    summonable = false,
    illusionable = false,
    pushable = false,
    convinceable = false,
    can_push_items = true,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 2000,
  },
  attacks = {
    {
      name = "melee",
      skill = 192,
      attack = 110,
    },
    {
      name = "physical",
      delay = 10,
      min = 0,
      max = -707,
      range = 7,
      shoot = "throwingknife",
    },
  },
  defenses = {
    armor = 64,
    defense = 72,
    spells = {
      {
        name = "healing",
        delay = 10,
        min = 200,
        max = 250,
        effect = "blueshimmer",
      },
    },
  },
  immunities = {
    fire = true,
    energy = true,
    poison = true,
    physical = false,
    outfit = false,
    life_drain = false,
    paralyze = false,
    invisible = true,
  },
  voices = {
    { text = "I kept my axe sharp, especially for you!" },
    { text = "Time for a little torturing practice!" },
    { text = "Scream for me!" },
  },
  loot = {
    { id = 6537, chance = 100000 }, -- Mr. Punish's handcuffs
    { id = 3031, chance = 90000, count_max = 158 }, -- gold coin
    { id = 3035, chance = 50000, count_max = 4 }, -- platinum coin
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 5944, chance = 85000 }, -- soul orb
    { id = 5479, chance = 10000 }, -- cat's paw
    { id = 6491, chance = 10000 }, -- bat decoration
    { id = 3275, chance = 10000 }, -- double axe
  },
}
