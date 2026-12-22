-- 7.4 badger (docs/740.md): the 7.72 file without the 7.5 worms.
-- Generated from XML. Source: monsters/badger.xml
return {
  schema = 1,
  name = "badger",
  description = "a badger",
  race = "blood",
  experience = 5,
  carry_strength = 100,
  speed = 30,
  mana_cost = 200,
  health = 23,
  max_health = 23,
  outfit = {
    look_type = 105,
    look_head = 0,
    look_body = 0,
    look_legs = 0,
    look_feet = 0,
    corpse = 4224,
  },
  target_strategy = { nearest = 100, weakest = 0, most_damage = 0, random = 0 },
  flags = {
    hostile = true,
    summonable = true,
    illusionable = true,
    pushable = true,
    convinceable = true,
    can_push_items = false,
    can_push_creatures = false,
    target_distance = 1,
    run_health = 10,
  },
  attacks = {
    {
      name = "melee",
      skill = 17,
      attack = 10,
      skill_factor = 1200,
      skill_next_level = 100,
      skill_add_count = 1,
    },
  },
  defenses = {
    armor = 1,
    defense = 3,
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
    { id = 3577, chance = 40000 }, -- meat
  },
}
