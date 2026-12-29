-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "Massacre",
  description = "Massacre",
  race = "blood",
  experience = 20000,
  speed = 175,
  mana_cost = 0,
  health = 32000,
  max_health = 32000,
  outfit = {
    look_type = 244,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6335,
  },
  change_target = { chance = 5 },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  lose_target = { chance = 5 },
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
      skill = 160,
      attack = 200,
    },
    {
      name = "physical",
      delay = 8,
      min = 0,
      max = -1100,
      range = 7,
      shoot = "largerock",
      effect = "explosionarea",
    },
  },
  defenses = {
    armor = 45,
    defense = 65,
    spells = {
      {
        name = "speed",
        delay = 12,
        speed = 95,
        duration = 10000,
        effect = "redshimmer",
      },
      {
        name = "healing",
        delay = 4,
        min = 600,
        max = 1090,
        effect = "fire",
      },
    },
  },
  immunities = {
    fire = true,
    energy = false,
    poison = false,
    physical = false,
    outfit = true,
    life_drain = false,
    paralyze = true,
    invisible = true,
  },
  voices = {
    { text = "HATE! HATE! KILL! KILL!", yell = true },
    { text = "GRRAAARRRHH!", yell = true },
    { text = "GRRRR!", yell = true },
  },
  loot = {
    { id = 3116, chance = 5880 }, -- big bone
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 3031, chance = 94120, count_max = 157 }, -- gold coin
    { id = 3422, chance = 500 }, -- great shield
    { id = 3577, chance = 88240, count_max = 9 }, -- meat
    { id = 5021, chance = 82350, count_max = 7 }, -- orichalcum pearl
    { id = 3106, chance = 64710 }, -- old twig
    { id = 3035, chance = 58820, count_max = 6 }, -- platinum coin
    { id = 6540, chance = 100000 }, -- piece of Massacre's shell
    { id = 5944, chance = 100000 }, -- soul orb
    { id = 3340, chance = 1000 }, -- heavy mace
    { id = 7403, chance = 900 }, -- berserker
    { id = 3360, chance = 3500 }, -- golden armor
    { id = 6104, chance = 1200 }, -- jewel case
  },
}
