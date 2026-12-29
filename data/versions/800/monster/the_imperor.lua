-- 7.9 boss of a throne room (raids/poi*.xml). Sabrehaven has no file of it: this is our 8.60 monster without the
-- resistances, damage types and items that came after 8.0.
return {
  schema = 1,
  name = "The Imperor",
  description = "The Imperor",
  race = "blood",
  experience = 8000,
  speed = 115,
  mana_cost = 0,
  health = 15000,
  max_health = 15000,
  outfit = {
    look_type = 237,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 6363,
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
    can_push_creatures = true,
    target_distance = 4,
    run_health = 1500,
  },
  attacks = {
    {
      name = "melee",
      skill = 90,
      attack = 100,
      poison_cycles = 280,
    },
    {
      name = "fire",
      delay = 5,
      min = -100,
      max = -350,
      range = 7,
      radius = 4,
      target = true,
      shoot = "fire",
      effect = "firearea",
    },
    {
      name = "fire",
      delay = 10,
      min = -100,
      max = -460,
      range = 7,
      radius = 2,
      target = true,
      shoot = "fire",
      effect = "firearea",
    },
  },
  defenses = {
    armor = 15,
    defense = 15,
    spells = {
      {
        name = "healing",
        delay = 3,
        min = 275,
        max = 840,
        effect = "redshimmer",
      },
      {
        name = "speed",
        delay = 8,
        speed = 95,
        duration = 5000,
        effect = "redshimmer",
      },
      {
        name = "invisible",
        delay = 13,
        duration = 10000,
        effect = "teleport",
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
    { text = "Poke! Poke! <chuckle>" },
    { text = "Let me tickle you with my trident!" },
  },
  summons = {
    max = 2,
    { name = "Diabolic Imp", delay = 5, max = 2 },
  },
  loot = {
    { id = 6499, chance = 100000 }, -- demonic essence
    { id = 3031, chance = 100000, count_max = 150 }, -- gold coin
    { id = 6534, chance = 100000 }, -- Imperor's trident
    { id = 3451, chance = 53850 }, -- pitchfork
    { id = 3320, chance = 11000 }, -- fire axe
    { id = 3035, chance = 46150, count_max = 3 }, -- platinum coin
    { id = 5944, chance = 100000 }, -- soul orb
    { id = 3382, chance = 30770 }, -- crown legs
    { id = 3364, chance = 7690 }, -- golden legs
    { id = 3019, chance = 15380 }, -- demonbone amulet
    { id = 3442, chance = 7690 }, -- tempest shield
    { id = 3415, chance = 15400 }, -- guardian shield
    { id = 3033, chance = 30770, count_max = 4 }, -- small amethyst
    { id = 3030, chance = 7690, count_max = 4 }, -- small ruby
  },
}
