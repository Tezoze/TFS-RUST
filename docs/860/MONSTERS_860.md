# 8.60 creatures

The world map is the 7.72 map, so the 8.60 shard needs the 8.60 state of the 160
creatures in `data/monster` (no new 8.x creatures). Each one whose 8.60 values differ
from 7.72 has an overlay file, `data/versions/860/monster/<same file>.lua`
([DATA_OVERLAYS.md](DATA_OVERLAYS.md)); 7.72, 8.0 and 10.98 still load `data/monster`
alone.

**137 overlays.** Fields changed: element modifiers (119 creatures), element immunities
(52), loot additions (125), loot removals (34), experience (28), hit points (9). No
summon or convince cost changed.

## Sources

TibiaWiki as it was during 8.60: each creature page's last revision before 8.61
(2010-08-23), and today's revision to spot 2010 values that were later corrected.

```
python3 tools/monsters-860/fetch_wiki_2010.py SCRATCH_DIR     # pages stay outside the repo
python3 tools/monsters-860/build_monsters_860.py SCRATCH_DIR [--report report.json] [--check]
```

The overlay header names the page, its revision id and date. The build only edits the
fields below in a copy of the base file; outfit, attacks, defenses, voices, summons and
flags stay as in 7.72. Rerunning it rewrites the overlays and deletes overlays it wrote
that are no longer needed; `--check` fails when an overlay would change.

Pages: 149 of the 160 creatures. No 8.60 page: `butterfly` (the wiki page is a list of
the coloured ones), `Yellow Butterfly` (page created 2011-07), `slime2` (second 7.72 slime
race), `Illusion` (the demon illusion of the 7.72 Ferumbras fight), `Gamemaster`,
`human`, and the 7.72 trap creatures `deathslicer`, `flamethrower`, `magicthrower`,
`plaguethrower`, `shredderthrower`. `beholder` and `elder beholder` use the 8.60 pages
"Bonelord" and "Elder Bonelord", `monk` "Monk (Creature)", the butterflies "Butterfly
(Blue)" and so on.

Excluded: **mimic**. The 2010 page describes the 8.x Dream Realm shapeshifter (30 hp,
0 exp, 0% on every element, no loot); the 7.72 mimic is a 29 hp creature with melee and
loot. The overlay would make it unkillable, so it keeps the 7.72 file.

## Engine

`elements = { fire = 110, ice = 80 }` in a monster file is the damage taken per element
in percent (TibiaWiki's "Fire 110%"; a missing key is 100). Keys: `physical`, `energy`,
`earth`, `fire`, `ice`, `holy`, `death`, `life_drain`, `drown`; an unknown key is a load
error. `immunities` gains `ice`, `holy` and `death` (written only when true, so the 7.72
files keep their eight keys).

`MechanicsProfile::monster_element_modifiers` (on from 8.1; 860 and 1098) turns them on
in `GameWorld::combat_execute_with_stimulus` (`idle_stimulus/damage.rs`), the shared
damage path of melee, distance, wands, spells, runes, fields and condition ticks:

- an ice, holy or death immunity, or an element at 0%, blocks the hit like the 7.72
  immunities (`EFFECT_BLOCK_HIT`, 0 damage), after the armor roll;
- otherwise each part of the hit is scaled by its element's percent, rounded up (TFS
  8.60 `Monster::blockHit`), before damage stimulus, mana shield and hit points.

7.72 races set none of this, so the gate only matters for a file that does.

## Rules

**Hit points, experience.** The 2010 `hp` / `exp`. Not applied when today's page has
the 7.72 value (the 2010 number was a wiki error, later corrected) or when the 2010
value is marked uncertain (`?`, `~`) and today's page does not confirm it.

**Summon, convince.** `summon` / `convince` (`--` = not possible) become `mana_cost`,
`flags.summonable`, `flags.convinceable`. All 149 agree with 7.72.

**Elements.** `physicalDmgMod`, `energyDmgMod`, `earthDmgMod`, `fireDmgMod`,
`iceDmgMod`, `holyDmgMod`, `deathDmgMod`, `hpDrainDmgMod`, `drownDmgMod`:

- 0% is the immunity flag (`physical`, `energy`, `poison` for earth, `fire`,
  `life_drain`, `ice`, `holy`, `death`); drown has no flag and is written as
  `drown = 0`. A 7.72 immunity the 2010 page does not give as 0% is dropped (dragon:
  poison immune in 7.72, earth 20% in 8.60).
- Other values go to `elements` (100 is left out).
- A value marked uncertain (`100%?`, `30%?`) is applied only when today's page gives the
  same exact value; a bound (`101%>?`, `99%<?`, `80%<`) is never applied. Both are listed
  under candidates when they are not 100.
- A 7.72 immunity is kept when the 2010 value is not 0% but today's page is (no
  creature needs this today).

The 2010 `immunities` field (invisibility, paralysis) is not applied; where it disagrees
with the 7.72 `invisible` / `paralyze` flags it is listed under candidates.

**Loot.** The 2010 `loot` list is matched to `data/items/860/items.ron` by name
(case, spaces, hyphens and apostrophes ignored; plurals; pickupable rows first, then the
lowest id; a row the base loot already uses wins).

- An item the 7.72 loot has and the 2010 page lists keeps its 7.72 chance and count
  (the 2010 count ranges are not applied).
- A 7.72 item missing from both the 2010 and today's list is removed; missing from 2010
  only, it stays (a gap in the 2010 list).
- A new item is added with the count from the 2010 range ("0-12 Burst Arrow": up to 12)
  and a chance from its 2010 rarity. The chances are the median 7.72 chance of the items
  the 2010 pages give that rarity (the build recalculates them):

  | 2010 rarity | chance (of 100000) | 7.72 rows measured |
  |-------------|--------------------|--------------------|
  | always | 100000 | 7 |
  | none (common) | 10000 | 659 |
  | semi-rare | 2500 | 113 |
  | rare | 800 | 150 |
  | very rare | 200 | 121 |

- An item marked uncertain in 2010 ("[[Bone]]?") is not added.
- Bosses (`isboss = yes`: Demodras, Dharalion, Fernfang, Ferumbras, General Murius,
  Grorlam, Morgaroth, Necropharus, Orshabaal, The Evil Eye, The Horned Fox, The Old
  Widow; Apocalypse, Bazir and Infernatil have no list) lose nothing, and their unlabelled 2010 items are not added:
  a boss list has no rarities to take a chance from. Both are listed under candidates.
- The coloured Easter eggs (chicken, rabbit) and bags are neither added nor removed.
- No loot list on the 2010 page (base loot kept): Apocalypse, Bazir, Infernatil ("Expect
  very rare items"), The Halloween Hare, gazer ("never killed").

Wiki names that are not the catalog name, mapped by hand in the build (`NAME_ALIASES`):

| 2010 page | catalog |
|-----------|---------|
| gp | gold coin |
| Apple | red apple |
| Grape | grapes |
| Mouldy Cheese | moldy cheese |
| Banshee Hair | hair of a banshee |
| Beholder Eye | beholder's eye |
| Golden Ring | gold ring |
| Tusk | elephant tusk |
| Orange / Green / Blue / Gemmed Book, Grey Small Book | the 7.72 book of that colour (2843, 2846, 2844, 2842, 2839) |

**Unmatched names: none.** Every 2010 loot name maps to a catalog item.

## Not applied: attacks

Attacks and spells keep their 7.72 values. The 2010 `abilities` field gives observed
damage ranges (dragon: Fire Wave 100-170, Great Fireball 60-110; the 7.72 file has
100-160 and 55-105), not the server's numbers, so none is applied. `--report` lists
each creature's 2010 abilities next to its changes for a later pass.

## Candidates (not applied)

- Apocalypse: hp 2010 "160000?" (uncertain), today 125000, base 125000
- Apocalypse: exp 2010 "80000?" (uncertain), today 30000, base 30000
- Demodras: boss loot without a rarity, not added: Platinum Coin, Onyx Arrow, Burst Arrow, Great Mana Potion, Great Health Potion, Steel Shield, Steel Helmet, Plate Legs, Small Diamond, Dragon Hammer, Dragon Shield, Serpent Sword, Wand of Inferno, Mace, Short Sword, Longsword, Broadsword, Double Axe, Crossbow, Stuffed Dragon, Red Dragon Leather, Red Dragon Scale, Wand of Dragonbreath
- Dharalion: hp 2010 380 not applied: today's page has the base 390
- Dharalion: boss loot without a rarity, not added: gp, Royal Spear, Arrow, Studded Helmet, Studded Armor, Brass Shield, Leather Boots, Apple, Long Sword, Waterskin, Bow, Poison Arrow, Grape, Candle, Parchment, Wand of Cosmic Energy, Holy Orchid, Great Mana Potion
- Dharalion: boss loot missing from the 2010 and today's lists, kept: grave flower
- Dipthrah: life_drain 2010 "0%?" not exact, not applied (today 0%?)
- Dipthrah: 2010 immunities "[[Invisibility]]." vs base paralyze=True (not applied)
- Fernfang: ice 2010 "30%?" not exact, not applied (today 30%?)
- Fernfang: boss loot without a rarity, not added: Platinum Coin, Scroll, Plate, Ankh, Safety Pin, Rope Belt
- Ferumbras: boss loot without a rarity, not added: Small Ruby, Small Topaz, Soul Orb, Gold Ingot, Emerald Bangle, Golden Armor, Jade Hammer, Spellbook of Mind Control, Spellbook of Lost Souls, Spellscroll of Prophecies, Glacier Kilt, Lightning Legs, Terra Legs, Magma Legs, Haunted Blade, Abyss Hammer, Berserker, Chaos Mace, Queen's Sceptre, Ornamented Axe, Vile Axe, Greenwood Coat, Divine Plate, Emerald Sword, Obsidian Truncheon, Spellbook of Dark Mysteries, Skullcrusher, Great Shield, Red Tome, Phoenix Shield, Hellforged Axe, Impaler, Tempest Shield, Velvet Mantle, Demonrage Sword, Bloody Edge, Demonwing Axe, Havoc Blade, Nightmare Blade, Runed Sword
- Ferumbras: boss loot missing from the 2010 and today's lists, kept: voodoo doll, strange symbol, stone skin amulet, stealth ring, skull staff, silver dagger, ring of the sky, ring of healing, purple tome, protection amulet, orb, might ring, magic light wand, life crystal, ice rapier, wand of decay, golden sickle, golden mug, giant sword, dragon hammer, crystal necklace, crystal ball, moonlight rod, ancient amulet
- General Murius: boss loot without a rarity, not added: Platinum Coin, Power Bolt, Piercing Bolt, Strong Health Potion, Axe, Brass Helmet, Leather Legs, Plate Shield, Sword, Mace, Shovel, Bronze Amulet, Crossbow, Bolts, Scale Armor, Chain Armor, Chain Helmet, Soldier Helmet, Hatchet, Torch, Combat Knife, Dead Snake, Carrot, Wand of Cosmic Energy
- Grorlam: physical 2010 "70%?" not exact, not applied (today 70%?)
- Grorlam: fire 2010 "110%?" not exact, not applied (today 110%?)
- Grorlam: holy 2010 "80%?" not exact, not applied (today 80%?)
- Grorlam: death 2010 "101%>?" not exact, not applied (today 101%>?)
- Grorlam: 2010 immunities "[[Invisibility]], [[Paralysis]]" vs base invisible=False (not applied)
- Grorlam: boss loot without a rarity, not added: platinum coin, Torch, Iron Ore, Carlin Sword, Sulphurous Stone, Shiny Stone
- Infernatil: hp 2010 160000 not applied: today's page has the base 110000
- Infernatil: exp 2010 85000 not applied: today's page has the base 30000
- Mahrdis: holy 2010 "120%>" not exact, not applied (today 120%>)
- Mahrdis: 2010 immunities "[[Invisibility]]." vs base paralyze=True (not applied)
- Morgaroth: physical 2010 "99%<?" not exact, not applied (today 50%?)
- Morgaroth: energy 2010 "99%<?" not exact, not applied (today 20%)
- Morgaroth: death 2010 "20%<?" not exact, not applied (today 20%<?)
- Morgaroth: boss loot without a rarity, not added: Platinum Coin, Demonic Essence, Gold Ingot, Demon Horn, Infernal Bolt, Assassin Star, Death Ring, Demonbone, Great Health Potion, Great Mana Potion, Great Spirit Potion, Magma Coat, Onyx Flail, Ultimate Health Potion
- Morgaroth: boss loot missing from the 2010 and today's lists, kept: voodoo doll, protection amulet, wand of decay, snakebite rod, golden sickle, dragon hammer, crystal necklace, big bone
- Morguthis: energy 2010 "80%<" not exact, not applied (today 75%)
- Morguthis: fire 2010 "80%<" not exact, not applied (today 75%)
- Morguthis: ice 2010 "80%<" not exact, not applied (today 80%?)
- Necropharus: boss loot without a rarity, not added: Snakebite Rod, Bowl, Grave Flower
- Necropharus: boss loot missing from the 2010 and today's lists, kept: bone
- Orshabaal: hp 2010 "20500~" (uncertain), today 22500, base 22500
- Orshabaal: ice 2010 "101%>?" not exact, not applied (today 101%>?)
- Orshabaal: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- Orshabaal: life_drain 2010 "0%?" not exact, not applied (today 0%?)
- Orshabaal: boss loot without a rarity, not added: Platinum Coin, Demonic Essence, Demon Horn, Gold Ingot, Coconut, Death Ring, Ultimate Health Potion, Great Spirit Potion, Great Health Potion, Great Mana Potion, Orshabaal's Brain, Robe of the Underworld
- Orshabaal: boss loot missing from the 2010 and today's lists, kept: moonlight rod
- Rahemos: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- Thalas: 2010 immunities "" vs base invisible=True (not applied)
- The Evil Eye: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- The Evil Eye: boss loot without a rarity, not added: Small Flask of Eyedrops, Terra Rod, Beholder Helmet, Terra Mantle
- The Halloween Hare: 2010 immunities "[[Paralysis]], [[Drunkenness]]." vs base invisible=True (not applied)
- The Horned Fox: ice 2010 "101%>?" not exact, not applied (today 101%>?)
- The Horned Fox: death 2010 "101%>?" not exact, not applied (today 101%>?)
- The Horned Fox: boss loot without a rarity, not added: Strong Health Potion, Axe, Brass Helmet, Leather Legs, Plate Shield, Sword, Mace, Shovel, Bronze Amulet, Crossbow, Bolts, Scale Armor, Chain Armor, Chain Helmet, Soldier Helmet, Torch, Combat Knife, Dead Snake, Carrot, Wand of Cosmic Energy, Piece of Warrior Armor, Minotaur Horn
- The Old Widow: physical 2010 "80%<?" not exact, not applied (today 80%<?)
- The Old Widow: energy 2010 "90%<?" not exact, not applied (today 90%<?)
- The Old Widow: earth 2010 "0%?" not exact, not applied (today 0%?)
- The Old Widow: boss loot without a rarity, not added: Platinum Coin, Stealth Ring, Energy Ring, Great Health Potion
- Vashresamun: 2010 immunities "[[Invisibility]]." vs base paralyze=True (not applied)
- black knight: holy 2010 "108%>?" not exact, not applied (today 108%>?)
- blue djinn: holy 2010 "99%?" not exact, not applied (today 80%)
- crab: ice 2010 "99%<?" not exact, not applied (today 80%)
- dwarf geomancer: death 2010 "101%>?" not exact, not applied (today 110%)
- efreet: death 2010 "99%<?" not exact, not applied (today 80%)
- elf: death 2010 "101%>?" not exact, not applied (today 110%)
- elf scout: death 2010 "101%>?" not exact, not applied (today 110%)
- fire devil: death 2010 "95%<?" not exact, not applied (today 80%)
- gargoyle: death 2010 "99%<?" not exact, not applied (today 60%)
- goblin: holy 2010 "99%<?" not exact, not applied (today 80%)
- marid: earth 2010 "99%<?" not exact, not applied (today 90%)
- marid: ice 2010 "101%>?" not exact, not applied (today 105%)
- marid: holy 2010 "99%<?" not exact, not applied (today 80%)
- marid: death 2010 "101%>?" not exact, not applied (today 108%)
- minotaur: death 2010 "105%>" not exact, not applied (today 110%)
- minotaur archer: death 2010 "101%>?" not exact, not applied (today 105%)
- orc: death 2010 "101%>?" not exact, not applied (today 110%)
- orc leader: death 2010 "101%>?" not exact, not applied (today 110%)
- orc rider: death 2010 "101%>?" not exact, not applied (today 110%)
- polar bear: energy 2010 "101%>?" not exact, not applied (today 105%)
- polar bear: fire 2010 "99%<?" not exact, not applied (today 90%)
- priestess: death 2010 "99%<?" not exact, not applied (today 90%)
- sheep: fire 2010 "101%>?" not exact, not applied (today 105%)
- skeleton: holy 2010 "101%>?" not exact, not applied (today 125%)
- spider: fire 2010 "101%>?" not exact, not applied (today 120%)
- stalker: death 2010 "99%<?" not exact, not applied (today 90%)
- stalker: loot "Stealth Ring" marked uncertain in 2010, not added
- swamp troll: earth 2010 "99%<?" not exact, not applied (today 85%)
- swamp troll: fire 2010 "101%>?" not exact, not applied (today 105%)
- tiger: ice 2010 "101%>?" not exact, not applied (today 110%)
- valkyrie: physical 2010 "101%>?" not exact, not applied (today 110%)
- valkyrie: holy 2010 "99%<?" not exact, not applied (today 95%)
- valkyrie: death 2010 "101%>?" not exact, not applied (today 105%)
- valkyrie: loot "Small Ruby" marked uncertain in 2010, not added
- war wolf: death 2010 "101%>?" not exact, not applied (today 110%)
- warlock: physical 2010 "101%>?" not exact, not applied (today 105%)
- warlock: holy 2010 "101%>?" not exact, not applied (today 108%)
- winter wolf: energy 2010 "101%>?" not exact, not applied (today 105%)
- winter wolf: holy 2010 "99%<?" not exact, not applied (today 90%)
- winter wolf: death 2010 "101%>?" not exact, not applied (today 110%)
- wolf: earth 2010 "99%<?" not exact, not applied (today 100%)
- wolf: ice 2010 "101%>?" not exact, not applied (today 110%)
- wolf: holy 2010 "99%<?" not exact, not applied (today 70%)
- wolf: death 2010 "101%>?" not exact, not applied (today 105%)
- yeti: earth 2010 "101%>?" not exact, not applied (today 100%)
- yeti: 2010 immunities "None." vs base invisible=True (not applied)

## Overlays

Changes per creature (`+` / `−` immunity gained / lost; loot added with its 2010
rarity).

| Creature | Hit points | Experience | Immunities | Elements (damage taken) | Loot added | Loot removed |
|----------|------------|------------|------------|-------------------------|------------|--------------|
| amazon |  |  |  | physical 105%, death 105% | protective charm (common), girlish hair decoration (common) |  |
| ancient scarab |  |  |  | physical 90%, energy 80%, fire 120%, ice 105% | scarab pincers (semi-rare), strong health potion (rare), terra hood (very rare) |  |
| Ashmunrah |  |  | −poison, +death | physical 90%, energy 80%, earth 75%, fire 105%, ice 80%, holy 110% | great mana potion (rare), mini mummy (rare) |  |
| assassin |  |  |  | physical 105%, death 105% | throwing star (common), viper star (semi-rare) |  |
| badger |  |  |  |  | acorn (common), beetroot (common), badger fur (common) | worm, meat |
| bandit |  |  |  | physical 110%, death 105% | tomato (common), steel shield (common) | meat |
| banshee |  |  | +death | holy 125%, drown 0% | petrified scream (semi-rare), strong mana potion (rare), hair of a banshee (rare), terra mantle (very rare) | mirror, dirty cape |
| bat |  |  |  | earth 120% | bat wing (rare) |  |
| bear |  |  |  | ice 110%, holy 90%, death 105% | bear paw (rare), honeycomb (rare) |  |
| behemoth |  |  | −fire, −energy, −poison | physical 90%, energy 90%, earth 20%, fire 70%, ice 110%, holy 70%, death 105% | battle stone (common), assassin star (common), great health potion (rare), perfect behemoth fang (rare), war axe (rare), behemoth claw (very rare), behemoth trophy (very rare), titan axe (very rare) |  |
| beholder |  |  |  | fire 110%, ice 80% | small flask of eyedrops (common), beholder's eye (rare), mana potion (rare) |  |
| black knight |  |  | −fire, −energy, +ice | physical 80%, energy 20%, fire 5%, death 80% | double axe (common), lightning legs (very rare), piggy bank (very rare) |  |
| black sheep |  |  |  |  | black wool (semi-rare) |  |
| blue djinn |  | 190 → 215 | −fire, −energy, −poison | energy 50%, fire 20%, ice 110%, death 112% | royal spear (common), mana potion (semi-rare), dirty turban (rare), blue piece of cloth (rare) |  |
| bonebeast |  |  | +death | fire 110%, holy 120%, drown 0% | health potion (semi-rare), bony tail (semi-rare), hardened bone (rare), bonebeast trophy (very rare) |  |
| bug |  |  |  | fire 110% |  |  |
| carniphila |  |  |  | energy 90%, fire 120%, ice 65% | corncob (common), carniphila seeds (common), seeds (rare) | meat, ham |
| cave rat |  |  |  | fire 110% |  |  |
| centipede |  | 30 → 34 |  | energy 90%, fire 115%, ice 80% | centipede leg (common) | sword, mace |
| chicken |  |  |  |  | chicken feather (common) |  |
| cobra |  |  |  | fire 110% | cobra tongue (common) |  |
| crab |  |  |  | energy 110%, fire 110%, drown 0% | crab pincers (common) |  |
| crocodile |  |  |  | physical 105%, energy 105%, earth 80%, fire 110%, ice 90% | piece of crocodile leather (common) | meat, leather legs, leather helmet |
| crypt shambler |  |  | +death | holy 125%, drown 0% | half-digested piece of meat (semi-rare) |  |
| cyclops |  |  |  | energy 75%, earth 110%, holy 80%, death 110% | cyclops toe (semi-rare), cyclops trophy (very rare), health potion (very rare) | ham |
| dark monk |  |  |  | physical 120%, holy 110%, death 60% | dark rosary (common), rope belt (semi-rare), book of prayers (rare), safety pin (rare), mana potion (rare) | staff, leather armor |
| deer |  |  |  |  | antlers (rare) |  |
| Demodras | 3750 → 4500 | 4000 → 6000 |  |  | dragon claw (always) |  |
| demon |  |  | −energy, −poison | physical 70%, energy 50%, earth 60%, ice 112%, holy 112%, death 70%, drown 0% | platinum coin (common), great health potion (semi-rare), great mana potion (semi-rare), ultimate health potion (common), assassin star (rare), demon horn (rare), demon trophy (very rare), demonrage sword (very rare) |  |
| demon skeleton |  |  | +death | holy 125%, drown 0% | demonic skeletal hand (common), mana potion (rare) |  |
| Dharalion |  |  | −poison |  | golden goblet (rare), cornucopia (rare) |  |
| Dipthrah |  |  | −poison, +death | energy 80%, earth 80%, holy 110% | great mana potion (common), mini mummy (very rare) |  |
| dragon |  |  | −poison | energy 80%, earth 20%, ice 110% | dragon's tail (common), green dragon leather (rare), green dragon scale (rare), strong health potion (rare), dragonbone staff (very rare) | mace |
| dragon lord |  |  | −poison, −life drain | energy 80%, earth 20%, ice 110% | royal spear (common), red dragon scale (common), red dragon leather (rare), strong health potion (rare), dragon slayer (very rare), dragon lord trophy (very rare) |  |
| dwarf |  |  | −poison | earth 90%, fire 105%, death 105% | iron ore (very rare) |  |
| dwarf geomancer |  | 245 → 265 | −fire, −poison | energy 90%, earth 80%, fire 40%, ice 105%, holy 90% | geomancer's robe (common), geomancer's staff (common), iron ore (very rare), terra boots (very rare) | studded legs, soldier helmet, leather boots |
| dwarf guard |  |  | −poison | physical 90%, earth 80%, fire 105%, death 105% | iron ore (rare), health potion (very rare) |  |
| dwarf soldier |  |  | −poison | earth 90%, fire 105%, death 105% | piercing bolt (semi-rare), iron ore (very rare), dwarven ring (very rare) |  |
| dworc fleshhunter |  | 35 → 40 |  | fire 110%, ice 110%, death 115% | bronze amulet (semi-rare) |  |
| dworc venomsniper |  | 30 → 35 |  | fire 115%, ice 113%, holy 80%, death 110% | seeds (very rare) |  |
| dworc voodoomaster |  | 50 → 55 |  | fire 115%, ice 110%, holy 70%, death 110% | bronze amulet (semi-rare), health potion (rare) |  |
| efreet |  | 300 → 410 | −fire, −energy, −poison | energy 40%, earth 90%, fire 10%, ice 105%, holy 108% | royal spear (common), jewelled belt (common), seeds (semi-rare), green piece of cloth (rare), noble turban (rare), magma monocle (rare), strong mana potion (semi-rare) |  |
| elder beholder |  |  |  | energy 80%, fire 110%, ice 70%, death 70% | small flask of eyedrops (common), elder beholder tentacle (common), giant eye (semi-rare), sniper arrow (semi-rare), strong mana potion (semi-rare), terra rod (rare), small emerald (very rare) |  |
| elephant |  |  |  | physical 75%, energy 110%, ice 80% |  |  |
| elf |  |  |  | holy 80% | gold coin (common), plum (common), plate shield (common), heaven blossom (rare), elvish talisman (rare) | red apple, brass shield |
| elf arcanist |  |  | −fire, −energy, −poison | energy 80%, fire 50%, holy 110%, death 80% | gold coin (common), elvish talisman (common), elven astral observer (common), health potion (semi-rare), strong mana potion (semi-rare), holy orchid (rare) | staff, bowl |
| elf scout |  |  |  | holy 80% | elven scouting glass (common), elvish talisman (semi-rare), heaven blossom (rare), elvish bow (very rare) |  |
| Fernfang |  | 400 → 600 | −poison | earth 50% | wooden whistle (rare), book of prayers (always) |  |
| Ferumbras | 28000 → 35000 | 9999 → 12000 | −fire | fire 10% | Ferumbras' hat (always) |  |
| fire devil |  | 110 → 145 |  | physical 105%, energy 70%, earth 80%, ice 120%, holy 110% | small pitchfork (common), wand of dragonbreath (very rare) | pitchfork |
| fire elemental |  |  | +death | ice 125% |  |  |
| flamingo |  |  |  |  | downy feather (common) |  |
| frost troll |  |  |  | energy 110%, earth 110%, fire 50%, holy 90%, death 115% | frosty ear of a troll (common) |  |
| gargoyle |  |  | −fire | physical 60%, fire 110% | potato (semi-rare), shiny stone (semi-rare), strawberry (semi-rare), stone wing (semi-rare), piece of marble rock (very rare) | studded club, meat, ham |
| gazer |  |  |  | energy 89%, fire 110%, ice 80% |  |  |
| General Murius |  | 300 → 450 |  |  | dwarven helmet (rare), minotaur horn (always), minotaur leather (always) |  |
| ghost |  |  | +death | drown 0% | ghostly tissue (semi-rare), white piece of cloth (rare) |  |
| ghoul |  |  | −poison, +death | energy 70%, earth 80%, ice 90%, holy 125%, drown 0% | rotten piece of cloth (common), ghoul snack (semi-rare), brown piece of cloth (rare), pile of grave earth (rare) | brass helmet |
| giant spider |  |  | −fire | energy 80%, fire 110%, ice 80% | poison arrow (common), spider silk (rare), strong health potion (rare), lightning headband (very rare) |  |
| goblin |  |  |  | energy 80%, earth 112%, death 110% | goblin ear (common) |  |
| green djinn |  | 190 → 215 | −fire, −energy, −poison | physical 80%, energy 50%, fire 20%, ice 110%, holy 113%, death 80% | royal spear (semi-rare), dirty turban (rare), mana potion (rare), green piece of cloth (rare), wand of inferno (very rare) |  |
| Grorlam | 2700 → 3000 | 1600 → 2400 |  | energy 80% |  |  |
| hero |  |  | −fire, −energy, −poison | physical 70%, energy 60%, earth 50%, fire 70%, ice 90%, holy 50%, death 120% | scroll of heroic deeds (common), small notebook (common), sniper arrow (common), red piece of cloth (semi-rare), great health potion (rare), piggy bank (very rare) |  |
| hunter |  |  |  | physical 110%, holy 80% | hunter's quiver (common), poison arrow (common), wolf trophy (very rare), lion trophy (very rare), sniper gloves (very rare), deer trophy (very rare) | leather legs, leather helmet |
| hydra | 2250 → 2350 |  |  | physical 105%, energy 110%, ice 50%, holy 70% | cucumber (common), hydra head (common), strong mana potion (very rare) | meat |
| kongra |  | 110 → 115 |  | energy 95%, earth 90%, fire 80%, ice 115%, death 105% | kongra's shoulderpad (common), health potion (semi-rare), ape fur (rare) |  |
| larva |  |  |  | energy 90%, fire 110%, ice 105% |  |  |
| lich |  |  | −fire, +death | energy 20%, holy 110% | strong mana potion (semi-rare), lightning boots (rare) |  |
| lion |  |  |  | earth 80%, ice 115%, holy 80%, death 108% | lion's mane (rare) |  |
| lizard sentinel |  | 105 → 110 |  | energy 90%, fire 110%, ice 80% | hunting spear (semi-rare), lizard leather (semi-rare), health potion (rare), lizard scale (rare) |  |
| lizard snakecharmer |  | 200 → 210 |  | physical 120%, energy 80%, fire 110%, ice 80% | lizard leather (semi-rare), lizard scale (rare), mana potion (very rare) |  |
| lizard templar |  | 145 → 155 |  | energy 80%, fire 110%, ice 90% | lizard leather (semi-rare), health potion (rare), lizard scale (rare) |  |
| Mahrdis |  |  | −poison, +death | energy 80%, earth 80%, ice 110% | great health potion (rare), mini mummy (very rare) |  |
| marid |  | 300 → 410 | −fire, −energy | energy 40%, fire 10% | royal spear (common), blue rose (semi-rare), strong mana potion (semi-rare), blue piece of cloth (semi-rare), noble turban (rare), seeds (rare), magma monocle (rare) |  |
| merlkin | 230 → 235 | 135 → 145 | −energy | energy 90%, fire 80%, ice 115%, holy 90%, death 105% | banana sash (common), mana potion (rare), ape fur (rare) |  |
| minotaur |  |  |  | fire 80%, ice 110%, holy 90% | minotaur horn (semi-rare), minotaur leather (rare) | leather legs, chain helmet |
| minotaur archer |  |  |  | fire 80%, ice 110%, holy 90% | broken crossbow (common), piece of archer armor (common), piercing bolt (common), minotaur leather (common), minotaur horn (common) | leather legs, leather helmet |
| minotaur guard |  |  |  | fire 80%, ice 110%, holy 90%, death 110% | minotaur horn (common), piece of warrior armor (common), minotaur leather (rare), health potion (common), strong health potion (very rare) | meat, leather legs, hatchet, chain legs |
| minotaur mage |  |  | −energy | energy 80%, earth 80%, ice 110%, holy 90%, death 110% | minotaur leather (common), minotaur horn (semi-rare), taurus mace (rare), purple robe (rare), mana potion (very rare) | knife, dead snake, combat knife, chain legs, brass armor |
| monk |  |  |  | physical 110%, holy 50%, death 50% | rope belt (common), safety pin (common), book of prayers (common) |  |
| Morgaroth |  |  |  | ice 105% | chain bolter (rare), dark lord's cape (rare), dragon robe (rare), fireborn giant armor (rare), great shield (rare), molten plate (rare), Morgaroth's heart (rare), obsidian truncheon (rare), royal crossbow (rare), the devileye (rare), the ironworker (rare), the stomper (rare) |  |
| Morguthis |  |  | −poison, +death | physical 80%, earth 110%, holy 120% | great health potion (rare), mini mummy (very rare), assassin star (very rare) |  |
| mummy |  |  | +death | ice 80%, holy 125%, drown 0% | flask of embalming fluid (common), gauze bandage (common), yellow piece of cloth (rare), mini mummy (very rare) |  |
| necromancer |  |  | −life drain | physical 105%, energy 80%, fire 105%, holy 105%, death 50%, drown 0% | poison arrow (common), book of necromantic rituals (common), strong mana potion (semi-rare), necromantic robe (rare), spellbook of warding (very rare), noble axe (very rare) |  |
| Necropharus |  | 700 → 1050 |  |  | soul stone (always) |  |
| Omruc |  |  | −poison, +death | energy 105%, earth 80%, fire 80%, ice 105%, holy 110% | onyx arrow (common), great health potion (common), mini mummy (rare), hammer of wrath (very rare) |  |
| orc |  |  |  | energy 80%, earth 110%, holy 90% | old and used backpack (common), orc leather (common), orc tooth (very rare) |  |
| orc berserker |  |  | −poison | energy 85%, earth 110%, holy 90%, death 110% | hunting spear (semi-rare), orc tooth (semi-rare), orcish gear (semi-rare) |  |
| orc leader |  |  |  | energy 80%, earth 110%, holy 80% | skull belt (common), orc leather (common), brown mushroom (common), orc tooth (common), royal spear (rare), health potion (very rare) | meat |
| orc rider |  |  |  | energy 80%, earth 110%, holy 90% | orc leather (common), orc tooth (rare), warwolf fur (rare) |  |
| orc shaman |  |  | −energy, −poison | energy 50%, earth 110%, holy 90%, death 105% | shamanic hood (common), broken shamanic staff (common), orc leather (common), orc tooth (rare) |  |
| orc spearman |  |  |  | energy 80%, earth 110%, holy 80%, death 110% | orc leather (common), orc tooth (very rare) |  |
| orc warlord |  |  | −fire | energy 80%, earth 110%, fire 20%, holy 90%, death 105% | orc leather (common), skull belt (common), broken helmet (common), orc tooth (common), hunting spear (common), health potion (rare), gold ring (very rare), magma boots (very rare), amazon armor (rare), amazon shield (rare) | meat |
| orc warrior |  |  |  | energy 70%, earth 110%, holy 90%, death 110% | broken helmet (common), orc leather (common), skull belt (common), orc tooth (rare), studded club (rare) |  |
| Orshabaal |  | 9999 → 10000 |  | death 50% |  |  |
| panda |  |  |  | fire 110% | bamboo stick (common) |  |
| pig |  |  |  |  | pig foot (semi-rare) |  |
| poison spider |  |  |  | fire 110% | poison spider shell (common) |  |
| polar bear |  |  |  | ice 80%, death 110% | polar bear paw (common) |  |
| priestess |  |  | −fire, −energy, −poison | physical 105%, earth 30%, fire 60%, holy 110% | black hood (common), dark rosary (common), cultish robe (semi-rare), mana potion (rare), piggy bank (very rare) |  |
| Rahemos |  |  | −fire, −energy, +ice, +death | physical 140%, energy 5%, fire 5% | great mana potion (common), mini mummy (very rare), necrotic rod (very rare) |  |
| rat |  |  |  | earth 75%, ice 110%, holy 90%, death 110% |  | worm |
| rotworm |  |  |  |  | lump of dirt (common) | legion helmet, katana, copper shield |
| scarab |  |  |  | physical 85%, energy 90%, fire 118%, ice 80% | piece of scarab shell (common) | heavy machete, arrow |
| scorpion |  |  |  | energy 80%, fire 110%, ice 110% | scorpion tail (semi-rare) |  |
| serpent spawn |  | 2000 → 3050 |  | energy 110%, fire 110%, ice 80% | onyx arrow (common), great mana potion (common), snake skin (common), winged tail (semi-rare), crown armor (rare), mercenary sword (rare), noble axe (rare), warrior helmet (rare), spellbook of mind control (very rare), swamplair armor (very rare) | fire sword, dragon scale mail, book |
| sheep |  |  |  |  | wool (common) |  |
| sibang |  | 100 → 105 |  | fire 75%, ice 115%, holy 90%, death 105% | banana sash (semi-rare), ape fur (rare) |  |
| skeleton |  |  | −poison, +death | drown 0% | pelvis bone (common) |  |
| skunk |  |  |  |  | bulb of garlic (common), skunk tail (rare) |  |
| slime |  |  |  | energy 110%, fire 110%, ice 80% |  |  |
| smuggler |  |  |  | physical 105%, death 105% | raspberry (semi-rare), deer trophy (very rare) | meat |
| snake |  |  |  | energy 80%, fire 110%, ice 110% |  |  |
| spider |  |  |  |  | spider fangs (rare) |  |
| spit nettle |  |  | −life drain | fire 110%, ice 80% | nettle spit (common), seeds (semi-rare), nettle blossom (semi-rare), stone herb (very rare) |  |
| stalker |  |  |  | physical 120%, holy 105% | miraculum (semi-rare) | leather legs |
| stone golem |  |  | −fire | physical 50%, energy 85%, fire 80%, ice 110%, death 80%, drown 0% | sulphurous stone (common), iron ore (semi-rare), ancient stone (rare), piece of marble rock (rare), shiny stone (rare) | torch, steel shield, scale armor |
| swamp troll |  |  |  |  | spear (common), swamp grass (rare), troll green (very rare) |  |
| tarantula |  |  |  | energy 90%, fire 115%, ice 110% | tarantula egg (common) |  |
| terror bird |  |  |  | energy 80%, earth 110%, fire 110%, ice 80%, death 105% | terrorbird beak (common), colourful feather (common), health potion (semi-rare), seeds (semi-rare) |  |
| Thalas |  |  | +death | energy 80%, fire 110%, ice 110%, holy 120% | stealth ring (rare), great health potion (rare), mini mummy (very rare) |  |
| The Evil Eye | 1100 → 1200 | 500 → 750 |  |  | beholder's eye (always) |  |
| The Halloween Hare |  |  | +ice, +holy, +death | drown 0% |  |  |
| The Horned Fox |  | 200 → 300 |  |  | piercing bolt (semi-rare), nose ring (always) |  |
| The Old Widow | 3550 → 3200 | 2800 → 4200 | −fire | fire 80% | spool of yarn (always), bloody edge (very rare), dreaded cleaver (very rare) |  |
| tiger |  |  |  | death 110% | striped fur (common) | ham |
| troll |  |  |  | energy 75%, earth 110%, holy 90%, death 110% | bunch of troll hair (rare) |  |
| valkyrie |  |  |  | fire 90%, ice 90% | protective charm (common), girlish hair decoration (common), hunting spear (common), health potion (very rare) |  |
| vampire | 450 → 475 | 290 → 305 | +death | physical 65%, fire 110%, holy 125%, drown 0% | blood preservation (common), strong health potion (semi-rare), vampire teeth (semi-rare) |  |
| Vashresamun |  |  | −poison, +death | energy 80%, earth 80%, fire 80%, ice 80%, holy 110% | great mana potion (common), mini mummy (very rare) |  |
| war wolf |  |  |  | earth 80%, ice 110%, holy 90% | wolf paw (rare), wolf trophy (very rare), warwolf fur (common) | meat |
| warlock | 3200 → 3500 |  | −poison, +ice | earth 5% | great health potion (common), great mana potion (common), assassin star (semi-rare), lightning robe (very rare), luminous orb (very rare), piggy bank (very rare) |  |
| wasp |  |  |  | fire 110% | honeycomb (semi-rare) |  |
| wild warrior |  |  |  | physical 105%, holy 90%, death 105% | egg (semi-rare) | meat |
| winter wolf |  |  |  | fire 90%, ice 80% | winter wolf fur (common) |  |
| witch |  |  | −poison | physical 110%, earth 80%, death 105% | witch broom (semi-rare), fern (very rare), witch hat (very rare), stuffed toad (very rare) | cheese, broom |
| wolf |  |  |  |  | wolf paw (rare) |  |
