-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/781/pirate skeleton.xml.
return {
  schema = 1,
  name = "pirate skeleton",
  description = "a pirate skeleton",
  race = "undead",
  experience = 85,
  speed = 45,
  mana_cost = 0,
  health = 190,
  max_health = 190,
  outfit = {
    look_type = 195,
    corpse = 6070,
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
    run_health = 20,
  },
  attacks = {
    {
      name = "melee",
      skill = 40,
      attack = 20,
    },
  },
  defenses = {
    armor = 18,
    defense = 19,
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
  loot = {
    { id = 3031, chance = 25600, count_max = 25 }, -- gold coin
    { id = 3115, chance = 7200 }, -- bone
    { id = 3116, chance = 6000 }, -- big bone
    { id = 3114, chance = 3800 }, -- skull
    { id = 3294, chance = 1300 }, -- short sword
    { id = 3337, chance = 1800 }, -- bone club
    { id = 3264, chance = 1200 }, -- sword
  },
}
