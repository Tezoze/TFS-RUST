-- 8.0 creature of SabrehavenServer, by tools/sabrehaven-800/convert_monsters.py from its monster/800/arena/greenhorn/bloodpaw.xml.
return {
  schema = 1,
  name = "Bloodpaw",
  description = "Bloodpaw",
  race = "blood",
  experience = 50,
  speed = 38,
  mana_cost = 0,
  health = 100,
  max_health = 100,
  outfit = {
    look_type = 42,
    corpse = 7349,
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
    target_distance = 1,
    run_health = 0,
  },
  attacks = {
    {
      name = "melee",
      skill = 10,
      attack = 40,
    },
  },
  defenses = {
    armor = 3,
    defense = 8,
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
    fire = 80,
    energy = 110,
  },
}
