# 8.60 creatures

Two sets of files. The 160 creatures of 7.72 in `data/monster` need their 8.60 state;
sections up to "Corpses" are about them. The 222 creatures that came from 7.8 to 8.60 are
in [New creatures](#new-creatures-78-to-860). Of the 160, each one whose 8.60 values differ
from 7.72 has an overlay file, `data/versions/860/monster/<same file>.lua`
([DATA_OVERLAYS.md](DATA_OVERLAYS.md)); 7.72, 8.0 and 10.98 still load `data/monster`
alone.

**146 overlays.** Fields changed: element modifiers (130 creatures), immunities (60),
loot additions (125), loot removals (35), experience (29), hit points (10), and flags or
attacks (11, column "Other" below). No summon or convince cost changed.

## Sources

TibiaWiki as it was during 8.60: each creature page's last revision before 8.61
(2010-08-23), and today's revision to spot 2010 values that were later corrected. For
attacks also the last revision before 7.8 (2006-08-01), the wiki's view of the 7.72
creature (`pages_772/`).

```
python3 tools/monsters-860/fetch_wiki_2010.py SCRATCH_DIR     # pages stay outside the repo
python3 tools/monsters-860/build_monsters_860.py SCRATCH_DIR [--report report.json] [--check]
```

The overlay header names the page, its revision id and date. The build only edits the
fields below in a copy of the base file; outfit, speed, armor, defenses, voices and
summons stay as in 7.72 (the 2010 infobox has no speed or armor field). Rerunning it rewrites the overlays and deletes overlays it wrote
that are no longer needed; `--check` fails when an overlay would change.

Pages: 155 of the 160 creatures. `beholder` and `elder beholder` use the 8.60 pages
"Bonelord" and "Elder Bonelord", `monk` "Monk (Creature)", the butterflies "Butterfly
(Blue)" and so on; the 7.72 trap creatures `deathslicer`, `flamethrower`,
`magicthrower`, `plaguethrower` and `shredderthrower` have their own pages (2009-2010
revisions: every element 0%, which adds the ice, holy and death immunities; their
"hp 0" means "cannot be killed" and is not applied); `slime2`, the slime that slimes and
Thalas summon, uses "Slime" (the wiki has one slime) for its elements only: its 55
experience is the 7.72 summoned race's, and ice 80% is not applied because the same page
notes "The summoned slimes are weak against ice damage +10%!".

No 8.60 creature page (searched by title, redirect and the wiki search): `butterfly` and
`yellow butterfly` (the 2010 "Butterfly" page lists blue, purple and red and says "There
are rumours of a yellow butterfly that has not yet been seen in Tibia"; "Yellow
Butterfly" / "Butterfly (Yellow)" were created later), `Illusion` (the demon illusion of
the 7.72 Ferumbras fight, not a race; no "Illusion" page), `Gamemaster` and `human`
(articles about the staff and the race, no creature infobox). They keep the 7.72 file.

**Mimic.** No longer excluded. The page's history shows it is the same chest-looking
creature as in 7.x (2005-2006 revisions: "Mimic is a summon. It looks like chest", 30 hp,
max damage 5; "CipSoft fixed this and Mimics cannot be summoned anymore"). The 8.60 page
(rev 249266, 2009-07-04) gives 30 hp, 0 exp, 0% on every element, max damage 0 ("They
don't attack and you can't kill them either"), no loot. The overlay applies that: an
unkillable mimic in the Dream Realm that does not attack and drops nothing.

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

Monster spells named `ice`, `holy` and `death` deal that element (`parse_spell_impact`,
`creature/monster_combat.rs`); `shoot = "smallice"` is the 8.x ice missile. No 7.72 race
uses them.

## Rules

**Hit points, experience.** The 2010 `hp` / `exp` (an `hp` of 0 is a trap page's "cannot
be killed" and is skipped). Not applied when today's page has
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
  same exact value. A bound (`101%>?`, `105%>`, `99%<?`, `80%<`; `99%?` and `101%?` were
  the wiki's "below / above 100" of the time) takes today's exact value when that value is
  inside the bound (minotaur death "105%>", today 110%: 110%). Others are listed under
  candidates when they are not 100.
- A 7.72 immunity is kept when the 2010 value is not 0% but today's page is (no
  creature needs this today).

The 2010 `immunities` field (invisibility, paralysis): an immunity it lists that the 7.72
file lacks is applied when today's page agrees (`senseinvis` / `paraimmune` = yes):
Grorlam sees invisible, the trap creatures cannot be paralysed. An immunity it leaves out
is not taken away (the 2010 lists are often incomplete); those are candidates.

**Flags.** `pushable`, `pushobjects` and `illusionable` (yes / no) become `pushable`,
`can_push_items` and `illusionable` when today's page gives the same answer: amazon and
minotaur archer can be pushed; Demodras and the blue and red butterflies cannot be
illusioned.

**Loot.** The 2010 `loot` list is matched to the 8.60 item catalog by name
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

## Attacks

The 2010 `abilities` field gives the damage players saw (dragon: Melee 0-120, Fire Wave
100-170), not the server's numbers, and most of it was already on the page in 7.72 times
(dragon 2006: Fire Wave 100-160, Melee 0-120). So a number is applied only when it shows a
change after 7.72:

- the 2010 range is exact (no `?`, `+`, `~`), and the 7.72-era page (last revision before
  7.8) gives a range for the same ability;
- the 7.72 file agrees with the 7.72-era page and not with the 2010 page (maxima within
  10% of each other agree).

Then the maximum becomes the 2010 one. Melee: the attack value whose engine ceiling,
`99 * attack * (skill * 5 + 50) / 10000` (`probe_value`, `combat.roll` 5 / 50 / 99), is
closest. Spells: `max` from 2010, `min` from 2010 when it is above 0, else the 7.72 `min`
scaled by the same factor. Spells are matched to the 7.72 attack by hand
(`SPELL_MATCH`); `SPELL_ELEMENT` changes the element when the 2010 text says so.

Applied:

- The Old Widow melee 0-611 to 0-701 (attack 95 to 109; wiki 2006 0-570, 2010 0-700);
- vampire life drain 55-105 to 50-200 (wiki 2006 50-100, 2010 50-200);
- dworc voodoomaster poison storm 6-18 to 8-25 (wiki 2006 5-20, 2010 0-25);
- hydra hot water wave physical 100-200 to ice 100-250 (wiki 2006 0-180, 2010 100-250
  "does ice damage").

Added from the update notes (TibiaWiki Updates/8.11, see
[TIBIAWIKI_UPDATES_780_860.md](TIBIAWIKI_UPDATES_780_860.md)), with the 2010 range; the
wiki gives no frequency, so `delay = 10` is TFS 8.60's chance of 10% per round (the
engine casts a spell when `rand() % delay == 0`):

- giant spider "gains a poison missile": Stalagmite 40-70, earth, range 7;
- hydra "gains an ice strike": Ice Missile 71-153, ice, range 7, `smallice` missile.

Creatures whose 2010 and today's pages both give max damage 0 lose their melee: mimic
(attack 9 to 0). The flamingo's 7.72 melee (0-3) stays: today's page gives no number.

Stays on the 7.72 data:

- every other melee and spell (the 2010 number agrees with the 7.72 file, or the 7.72-era
  page has no number to compare, or the file did not match the 7.72-era page; each listed
  under candidates);
- creature speed and armor (no 2010 field);
- summon counts: where the 2010 page gives one (Fernfang 0-3, Ferumbras 0-3, Infernatil
  0-2, Morguthis 0-3, The Evil Eye 0-5) the 7.72-era page has none, so there is no sign
  of a change;
- the demon's 8.11 haste and paralyze: the wiki gives no speed values, and TFS's speed
  units are not the 7.72 engine's;
- spells the 8.1 element system may have moved to death or holy (sudden death, death hit):
  the 2010 pages link the spell name only, without an element.

**Freezing, dazzled, cursed (8.1).** The engine has the conditions (`elemental_conditions`,
`CONDITION_FREEZING` / `DAZZLED` / `CURSED`), but no creature in the data gets one. None of
the 155 2010 pages (the cache above, `pages/`) mentions freezing, frozen, dazzled or
cursed; the only 2010 ice, holy or death attacks are direct damage (the yeti's snow wave,
the hydra's ice wave and missile, the death hits and missiles), which the overlays already
carry or leave as in 7.72. Today's pages mention a curse only in lore (banshee, dworc
voodoomaster, skunk, scarab, warlock). So these 160 get none; some of the
[new creatures](#new-creatures-78-to-860) do.

## New creatures (7.8 to 8.60)

222 files in `data/versions/860/monster` whose first line starts with `-- 8.60 creature`.
They are the creatures a full 8.60 world map uses and 7.72 lacks, and what those summon.

| From | What |
|------|------|
| TibiaWiki as of 8.60 (211 of 222 have a page) | hit points, experience, elements, immunities, flags, highest melee hit, loot |
| a TFS 1.x data pack | outfit, corpse, speed, armor, defense, spells, voices, behaviour, and everything for the 11 without a page |

```
python3 tools/monsters-860/import_monsters_860.py TFS_MONSTER_DIR SPAWNS.xml ITEM_MAP.json OUT_DIR
python3 tools/monsters-860/fetch_wiki_2010.py WIKI_DIR --repo OUT_DIR
python3 tools/monsters-860/build_monsters_860.py WIKI_DIR --import OUT_DIR [--check]
```

**From TFS numbers to 7.72 numbers**, measured on the 154 creatures both packs have:

- speed is `(tfs - 80) / 2` (exact for 116), and a speed of 0, for what stands still, is -1, as 7.72 has it for its traps; armor is the same (104);
- the highest melee hit is `99 * attack * (skill * 5 + 50) / 10000`, with skill and attack
  about 3 to 2;
- spell delay is `interval / 2000 * 100 / chance`;
- a slow is about `tfs / 10 - 15` percent (at most -100), a haste `tfs / 5` (at most 95);
- one that has only a melee attack and never flees walks up to its target, whatever
  distance the pack gives (lizard magistratus).

Loot chances come from the wiki's rarity word: common 10%, semi-rare 2.5%, rare 0.8%, very
rare 0.2%, always 100%.

**Spells they brought.** Monster spells `drown`, `freezecondition` and `cursecondition`, and
the missile and effect names of the 8.x client. A curse starts at 1 and grows 20% a hit
(TibiaWiki "Cursed" rev 218853); freezing takes 8 hit points every 4 rounds. Both need
`elemental_conditions`, which 7.72 and 8.0 do not have.

**Not from 8.60 or not exact:**

- Left out: Stampor and Blood Priest. The 8.60 client has no outfit 381 or 553.
- Newer than 8.60 but kept: nomad, renegade knight, vicious squire, vile grandmaster. They
  leave a plain human corpse.
- No 8.60 page, so all numbers are the pack's: those four, deaththrower, demon goblin,
  mooh'tah master, phantasm summon, pink butterfly, yalahari, yalaharimonster.
- Dropped: attacks without damage that only show an effect, the bleeding attack, the dwarf
  henchman's drowning, and the loot Draken Boots and Shield of Care (not in the catalog).

`monsters_860_tests.rs` checks that every spell, effect, outfit, corpse and summon is known
and in the client's range, and lets each creature fight a player for a minute.

## Corpses, skinning and slime

**No loot bags (8.6).** TibiaWiki Updates/8.6: "Loot no longer comes in bags. All loot is
visible directly when you open the corpse." The engine still rolls the 7.72 spawn
inventory, where weapons, shields, wands and items with charges or a duration go into a
bag (`monster/loot_772.rs`). `MechanicsProfile::corpse_loot_loose` (8.6; on for 860,
`corpse_loot_loose`, on from 8.60) empties that bag into the corpse when the
creature dies and deletes it (`drop_monster_corpse`, `creature/monster_inventory.rs`); a
full corpse drops the rest, as in 7.72. A bag that is itself loot (dark monk) is an item
inside the spawn bag and ends up loose like the rest.

**Skinning and dusting (7.8).** `data/versions/800/scripts/actions/tools/skinning.lua` (8.0 and 8.60).
TibiaWiki "Skinning" rev 265644 (2009-10-22), "Obsidian Knife" rev 321494, "Blessed
Wooden Stake" rev 317453:

| Tool | Body (first decay state) | Product |
|------|--------------------------|---------|
| Obsidian Knife 5908 | minotaur, archer, mage, guard (4011, 4052, 4047, 4057) | minotaur leather 5878 |
| | lizard sentinel, snakecharmer, templar (4324, 4327, 4321) | lizard leather 5876 |
| | dragon (4025) | green dragon leather 5877 |
| | dragon lord, Demodras (4062) | red dragon leather 5948 |
| | bonebeast (4212) | hardened bone 5925 |
| | behemoth (4112) | perfect behemoth fang 5893 |
| Blessed Wooden Stake 5942 | vampire (4137) | vampire dust 5905 |
| | demon (4097) | demon dust 5906 |

The body must be in its first decay state and at least 10 seconds old ("You can skin the
body 10 seconds after its death and before it starts to rot", rev 121730, 2007; "Corpses
can be skinned starting 10 seconds after death and before the body gets in the second state
of decay", rev 265644). The age is the body type's duration minus the time it has left; a
body that is not decaying (placed by the map) counts as old, and too early the use does
nothing. Success puts the product in the tool's
container with a green spark, failure shows a yellow spark, and the body rots to its next
state either way, so it cannot be skinned twice. The wiki gives no chance ("may vary from
creature to creature"); the chances are TFS 8.60's (minotaurs 7%, lizards and bonebeasts
6%, dragons 5%, behemoth 10%, vampire 6%, demon 3%). Every corpse, product and tool is in
the 8.60 catalog. Not done: the "Lord of the Elements" (neutral matter), "The Mutated
Pumpkin" and the 8.6 high class lizards are not 7.72 creatures.

**Ice carving (8.0).** The knife used four times in a row on an ice cube carves an ice
mammoth ("Obsidian Knife" rev 128387, 2007-11: "Since the summer update it is possible to
carve Ice Sculptures when using it four times on an Ice cube successfully"; rev 321494; "Ice
Mammoth" rev 129041: "a large chance of breaking the ice cube"). Stages 7441 ice cube, 7442
"a rough shape of a head", 7444 "a head with tusks", 7445 "a mammoth", 7446 ice mammoth
(both catalogs). Each cut succeeds with 30, 20, 10 and 5% ("Ice Mammoth" rev 319667,
2010-08: the last one "assumed to be approximately 5%"; the 2007 pages give no numbers, so
8.0 uses the same) and otherwise breaks the cube. The wiki names no effect: a green spark
for a cut, a puff when the cube breaks. Ice cubes drop from 8.x creatures the data does not
have yet.

**Slime (7.9).** TibiaWiki "Updates/7.9" rev 257208: "Poison Damage when drinking slime
has been reduced and will stop before the character dies"; "Slime (Liquid)" rev 277578:
"Damage is equal to the damage from a Poison Field". The `fluids.lua` overlay arms
the poison field's pool (100, items.ron 2121) instead of 200, with `DAMAGE_NONLETHAL`:
the poison it arms (`ActiveCondition::non_lethal`) stops at the tick that would kill,
leaving 1 hit point (`process_skills.rs`). A stronger poison that replaces it is lethal
again. 8.0 has the same rule (`data/versions/800/scripts/actions/other/fluids.lua`, which 8.60
inherits); 7.72 keeps the 200 lethal slime.

## Candidates (not applied)

Each line says why: an uncertain or bounded value that today's page does not settle, a
2010 value today's page corrects back to 7.72, a boss loot list without rarities (no
chance to take; today's lists mostly have none either), an immunity the 2010 list leaves
out, or an attack number that shows no change since 7.72.

- Apocalypse: hp 2010 "160000?" (uncertain), today 125000, base 125000
- Apocalypse: exp 2010 "80000?" (uncertain), today 30000, base 30000
- Demodras: melee max 396, wiki 7.72-era 0-200, 2010 0-235: not applied
- Demodras: fire wave 250-550: wiki 7.72-era 300-510, 2010 300-550; not applied
- Demodras: boss loot without a rarity, not added: Platinum Coin, Onyx Arrow, Burst Arrow, Great Mana Potion, Great Health Potion, Steel Shield, Steel Helmet, Plate Legs, Small Diamond, Dragon Hammer, Dragon Shield, Serpent Sword, Wand of Inferno, Mace, Short Sword, Longsword, Broadsword, Double Axe, Crossbow, Stuffed Dragon, Red Dragon Leather, Red Dragon Scale, Wand of Dragonbreath
- Dharalion: hp 2010 380 not applied: today's page has the base 390
- Dharalion: boss loot without a rarity, not added: gp, Royal Spear, Arrow, Studded Helmet, Studded Armor, Brass Shield, Leather Boots, Apple, Long Sword, Waterskin, Bow, Poison Arrow, Grape, Candle, Parchment, Wand of Cosmic Energy, Holy Orchid, Great Mana Potion
- Dharalion: boss loot missing from the 2010 and today's lists, kept: grave flower
- Dipthrah: life_drain 2010 "0%?" not exact, not applied (today 0%?)
- Dipthrah: 2010 immunities "[[Invisibility]]." vs base paralyze=True (today paraimmune=yes; not applied)
- Fernfang: ice 2010 "30%?" not exact, not applied (today 30%?)
- Fernfang: boss loot without a rarity, not added: Platinum Coin, Scroll, Plate, Ankh, Safety Pin, Rope Belt
- Ferumbras: boss loot without a rarity, not added: Small Ruby, Small Topaz, Soul Orb, Gold Ingot, Emerald Bangle, Golden Armor, Jade Hammer, Spellbook of Mind Control, Spellbook of Lost Souls, Spellscroll of Prophecies, Glacier Kilt, Lightning Legs, Terra Legs, Magma Legs, Haunted Blade, Abyss Hammer, Berserker, Chaos Mace, Queen's Sceptre, Ornamented Axe, Vile Axe, Greenwood Coat, Divine Plate, Emerald Sword, Obsidian Truncheon, Spellbook of Dark Mysteries, Skullcrusher, Great Shield, Red Tome, Phoenix Shield, Hellforged Axe, Impaler, Tempest Shield, Velvet Mantle, Demonrage Sword, Bloody Edge, Demonwing Axe, Havoc Blade, Nightmare Blade, Runed Sword
- Ferumbras: boss loot missing from the 2010 and today's lists, kept: voodoo doll, strange symbol, stone skin amulet, stealth ring, skull staff, silver dagger, ring of the sky, ring of healing, purple tome, protection amulet, orb, might ring, magic light wand, life crystal, ice rapier, wand of decay, golden sickle, golden mug, giant sword, dragon hammer, crystal necklace, crystal ball, moonlight rod, ancient amulet
- General Murius: boss loot without a rarity, not added: Platinum Coin, Power Bolt, Piercing Bolt, Strong Health Potion, Axe, Brass Helmet, Leather Legs, Plate Shield, Sword, Mace, Shovel, Bronze Amulet, Crossbow, Bolts, Scale Armor, Chain Armor, Chain Helmet, Soldier Helmet, Hatchet, Torch, Combat Knife, Dead Snake, Carrot, Wand of Cosmic Energy
- Grorlam: physical 2010 "70%?" not exact, not applied (today 70%?)
- Grorlam: fire 2010 "110%?" not exact, not applied (today 110%?)
- Grorlam: holy 2010 "80%?" not exact, not applied (today 80%?)
- Grorlam: death 2010 "101%>?" not exact, not applied (today 101%>?)
- Grorlam: melee max 252, wiki 7.72-era 0-300, 2010 0-300: not applied
- Grorlam: boss loot without a rarity, not added: platinum coin, Torch, Iron Ore, Carlin Sword, Sulphurous Stone, Shiny Stone
- Infernatil: hp 2010 160000 not applied: today's page has the base 110000
- Infernatil: exp 2010 85000 not applied: today's page has the base 30000
- Mahrdis: holy 2010 "120%>" not exact, not applied (today 120%>)
- Mahrdis: 2010 immunities "[[Invisibility]]." vs base paralyze=True (today paraimmune=yes; not applied)
- Mahrdis: melee max 155, wiki 7.72-era 0-40, 2010 0-400: not applied
- Morgaroth: physical 2010 "99%<?" not exact, not applied (today 50%?)
- Morgaroth: death 2010 "20%<?" not exact, not applied (today 20%<?)
- Morgaroth: great fireball 100-900: wiki 7.72-era 0-1200, 2010 500-600; not applied
- Morgaroth: boss loot without a rarity, not added: Platinum Coin, Demonic Essence, Gold Ingot, Demon Horn, Infernal Bolt, Assassin Star, Death Ring, Demonbone, Great Health Potion, Great Mana Potion, Great Spirit Potion, Magma Coat, Onyx Flail, Ultimate Health Potion
- Morgaroth: boss loot missing from the 2010 and today's lists, kept: voodoo doll, protection amulet, wand of decay, snakebite rod, golden sickle, dragon hammer, crystal necklace, big bone
- Morguthis: ice 2010 "80%<" not exact, not applied (today 80%?)
- Necropharus: boss loot without a rarity, not added: Snakebite Rod, Bowl, Grave Flower
- Necropharus: boss loot missing from the 2010 and today's lists, kept: bone
- Orshabaal: hp 2010 "20500~" (uncertain), today 22500, base 22500
- Orshabaal: ice 2010 "101%>?" not exact, not applied (today 101%>?)
- Orshabaal: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- Orshabaal: life_drain 2010 "0%?" not exact, not applied (today 0%?)
- Orshabaal: great fireball 310-600: wiki 7.72-era 0-600, 2010 0-650; not applied
- Orshabaal: boss loot without a rarity, not added: Platinum Coin, Demonic Essence, Demon Horn, Gold Ingot, Coconut, Death Ring, Ultimate Health Potion, Great Spirit Potion, Great Health Potion, Great Mana Potion, Orshabaal's Brain, Robe of the Underworld
- Orshabaal: boss loot missing from the 2010 and today's lists, kept: moonlight rod
- Rahemos: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- Thalas: 2010 immunities "" vs base invisible=True (today senseinvis=yes; not applied)
- Thalas: 2010 immunities "" vs base paralyze=True (today paraimmune=yes; not applied)
- The Evil Eye: holy 2010 "101%>?" not exact, not applied (today 101%>?)
- The Evil Eye: boss loot without a rarity, not added: Small Flask of Eyedrops, Terra Rod, Beholder Helmet, Terra Mantle
- The Halloween Hare: 2010 immunities "[[Paralysis]], [[Drunkenness]]." vs base invisible=True (today senseinvis=yes; not applied)
- The Horned Fox: ice 2010 "101%>?" not exact, not applied (today 101%>?)
- The Horned Fox: death 2010 "101%>?" not exact, not applied (today 101%>?)
- The Horned Fox: boss loot without a rarity, not added: Strong Health Potion, Axe, Brass Helmet, Leather Legs, Plate Shield, Sword, Mace, Shovel, Bronze Amulet, Crossbow, Bolts, Scale Armor, Chain Armor, Chain Helmet, Soldier Helmet, Torch, Combat Knife, Dead Snake, Carrot, Wand of Cosmic Energy, Piece of Warrior Armor, Minotaur Horn
- The Old Widow: physical 2010 "80%<?" not exact, not applied (today 80%<?)
- The Old Widow: energy 2010 "90%<?" not exact, not applied (today 90%<?)
- The Old Widow: earth 2010 "0%?" not exact, not applied (today 0%?)
- The Old Widow: boss loot without a rarity, not added: Platinum Coin, Stealth Ring, Energy Ring, Great Health Potion
- Vashresamun: 2010 immunities "[[Invisibility]]." vs base paralyze=True (today paraimmune=?; not applied)
- amazon: melee max 26, wiki 7.72-era 0-45, 2010 0-45: not applied
- banshee: melee max 81, wiki 7.72-era 0-200, 2010 0-100: not applied
- behemoth: distance fighting 125-185: wiki 7.72-era 0-180, 2010 0-200; not applied
- black knight: holy 2010 "108%>?" not exact, not applied (today 108%>?)
- blue djinn: melee max 89, wiki 7.72-era 0-120, 2010 0-110: not applied
- cyclops: melee max 89, wiki 7.72-era 0-100, 2010 0-105: not applied
- dragon: melee max 135, wiki 7.72-era 0-120, 2010 0-120: not applied
- dragon: fire wave 100-160: wiki 7.72-era 100-160, 2010 100-170; not applied
- dragon lord: great fireball 120-180: wiki 7.72-era 100-175, 2010 100-200; not applied
- dwarf soldier: melee max 54, wiki 7.72-era 0-80, 2010 0-70: not applied
- dworc fleshhunter: melee max 29, wiki 7.72-era 0-25, 2010 0-25: not applied
- fire devil: fireball 60-90: wiki 7.72-era 0-100, 2010 60-95; not applied
- ghoul: melee max 60, wiki 7.72-era 0-50, 2010 0-70: not applied
- ghoul: life drain 15-25: wiki 7.72-era 0-25, 2010 15-27; not applied
- green djinn: melee max 89, wiki 7.72-era 0-120, 2010 0-110: not applied
- hydra: melee max 224, wiki 7.72-era 0-150, 2010 0-268: not applied
- kongra: melee max 74, wiki 7.72-era 0-50, 2010 0-60: not applied
- marid: melee max 112, wiki 7.72-era 0-130, 2010 0-90: not applied
- mimic: 2010 immunities "[[Invisibility]], [[Paralysis]]" vs base invisible=False (today senseinvis=?; not applied)
- mimic: 2010 immunities "[[Invisibility]], [[Paralysis]]" vs base paralyze=False (today paraimmune=?; not applied)
- orc leader: melee max 147, wiki 7.72-era 0-185, 2010 0-185: not applied
- orc shaman: pushobjects 2010 yes, today no, base can_push_items=False: not applied
- sibang: small stone 35-55: wiki 7.72-era 0-40, 2010 0-55; not applied
- skeleton: life drain 7-13: wiki 7.72-era 0-15, 2010 7-13; not applied
- slime2: exp not applied: the page gives the spawned slime's experience
- slime2: ice not applied: the page notes summoned slimes take +10% ice, against ice 80%
- stalker: loot "Stealth Ring" marked uncertain in 2010, not added
- valkyrie: melee max 44, wiki 7.72-era 0-70, 2010 0-70: not applied
- valkyrie: loot "Small Ruby" marked uncertain in 2010, not added
- wolf: earth 2010 "99%<?" not exact, not applied (today 100%)
- yeti: earth 2010 "101%>?" not exact, not applied (today 100%)
- yeti: 2010 immunities "None." vs base invisible=True (today senseinvis=yes; not applied)
- yeti: melee max 233, wiki 7.72-era 0-190, 2010 0-200: not applied

## Overlays

Changes per creature (`+` / `−` immunity gained / lost; loot added with its 2010
rarity).

| Creature | Hit points | Experience | Immunities | Elements (damage taken) | Loot added | Loot removed | Other |
|----------|------------|------------|------------|-------------------------|------------|--------------|-------|
| amazon |  |  |  | physical 105%, death 105% | protective charm (common), girlish hair decoration (common) |  | pushable False → True |
| ancient scarab |  |  |  | physical 90%, energy 80%, fire 120%, ice 105% | scarab pincers (semi-rare), strong health potion (rare), terra hood (very rare) |  |  |
| Ashmunrah |  |  | −poison, +death | physical 90%, energy 80%, earth 75%, fire 105%, ice 80%, holy 110% | great mana potion (rare), mini mummy (rare) |  |  |
| assassin |  |  |  | physical 105%, death 105% | throwing star (common), viper star (semi-rare) |  |  |
| badger |  |  |  |  | acorn (common), beetroot (common), badger fur (common) | worm, meat |  |
| bandit |  |  |  | physical 110%, death 105% | tomato (common), steel shield (common) | meat |  |
| banshee |  |  | +death | holy 125%, drown 0% | petrified scream (semi-rare), strong mana potion (rare), hair of a banshee (rare), terra mantle (very rare) | mirror, dirty cape |  |
| bat |  |  |  | earth 120% | bat wing (rare) |  |  |
| bear |  |  |  | ice 110%, holy 90%, death 105% | bear paw (rare), honeycomb (rare) |  |  |
| behemoth |  |  | −fire, −energy, −poison | physical 90%, energy 90%, earth 20%, fire 70%, ice 110%, holy 70%, death 105% | battle stone (common), assassin star (common), great health potion (rare), perfect behemoth fang (rare), war axe (rare), behemoth claw (very rare), behemoth trophy (very rare), titan axe (very rare) |  |  |
| beholder |  |  |  | fire 110%, ice 80% | small flask of eyedrops (common), beholder's eye (rare), mana potion (rare) |  |  |
| black knight |  |  | −fire, −energy, +ice | physical 80%, energy 20%, fire 5%, death 80% | double axe (common), lightning legs (very rare), piggy bank (very rare) |  |  |
| black sheep |  |  |  |  | black wool (semi-rare) |  |  |
| Blue Butterfly |  |  |  |  |  |  | illusionable True → False |
| blue djinn |  | 190 → 215 | −fire, −energy, −poison | energy 50%, fire 20%, ice 110%, holy 80%, death 112% | royal spear (common), mana potion (semi-rare), dirty turban (rare), blue piece of cloth (rare) |  |  |
| bonebeast |  |  | +death | fire 110%, holy 120%, drown 0% | health potion (semi-rare), bony tail (semi-rare), hardened bone (rare), bonebeast trophy (very rare) |  |  |
| bug |  |  |  | fire 110% |  |  |  |
| carniphila |  |  |  | energy 90%, fire 120%, ice 65% | corncob (common), carniphila seeds (common), seeds (rare) | meat, ham |  |
| cave rat |  |  |  | fire 110% |  |  |  |
| centipede |  | 30 → 34 |  | energy 90%, fire 115%, ice 80% | centipede leg (common) | sword, mace |  |
| chicken |  |  |  |  | chicken feather (common) |  |  |
| cobra |  |  |  | fire 110% | cobra tongue (common) |  |  |
| crab |  |  |  | energy 110%, fire 110%, ice 80%, drown 0% | crab pincers (common) |  |  |
| crocodile |  |  |  | physical 105%, energy 105%, earth 80%, fire 110%, ice 90% | piece of crocodile leather (common) | meat, leather legs, leather helmet |  |
| crypt shambler |  |  | +death | holy 125%, drown 0% | half-digested piece of meat (semi-rare) |  |  |
| cyclops |  |  |  | energy 75%, earth 110%, holy 80%, death 110% | cyclops toe (semi-rare), cyclops trophy (very rare), health potion (very rare) | ham |  |
| dark monk |  |  |  | physical 120%, holy 110%, death 60% | dark rosary (common), rope belt (semi-rare), book of prayers (rare), safety pin (rare), mana potion (rare) | staff, leather armor |  |
| deathslicer |  |  | +ice, +holy, +death, +paralyze | drown 0% |  |  |  |
| deer |  |  |  |  | antlers (rare) |  |  |
| Demodras | 3750 → 4500 | 4000 → 6000 |  |  | dragon claw (always) |  | illusionable True → False |
| demon |  |  | −energy, −poison | physical 70%, energy 50%, earth 60%, ice 112%, holy 112%, death 70%, drown 0% | platinum coin (common), great health potion (semi-rare), great mana potion (semi-rare), ultimate health potion (common), assassin star (rare), demon horn (rare), demon trophy (very rare), demonrage sword (very rare) |  |  |
| demon skeleton |  |  | +death | holy 125%, drown 0% | demonic skeletal hand (common), mana potion (rare) |  |  |
| Dharalion |  |  | −poison |  | golden goblet (rare), cornucopia (rare) |  |  |
| Dipthrah |  |  | −poison, +death | energy 80%, earth 80%, holy 110% | great mana potion (common), mini mummy (very rare) |  |  |
| dragon |  |  | −poison | energy 80%, earth 20%, ice 110% | dragon's tail (common), green dragon leather (rare), green dragon scale (rare), strong health potion (rare), dragonbone staff (very rare) | mace |  |
| dragon lord |  |  | −poison, −life_drain | energy 80%, earth 20%, ice 110% | royal spear (common), red dragon scale (common), red dragon leather (rare), strong health potion (rare), dragon slayer (very rare), dragon lord trophy (very rare) |  |  |
| dwarf |  |  | −poison | earth 90%, fire 105%, death 105% | iron ore (very rare) |  |  |
| dwarf geomancer |  | 245 → 265 | −fire, −poison | energy 90%, earth 80%, fire 40%, ice 105%, holy 90%, death 110% | geomancer's robe (common), geomancer's staff (common), iron ore (very rare), terra boots (very rare) | studded legs, soldier helmet, leather boots |  |
| dwarf guard |  |  | −poison | physical 90%, earth 80%, fire 105%, death 105% | iron ore (rare), health potion (very rare) |  |  |
| dwarf soldier |  |  | −poison | earth 90%, fire 105%, death 105% | piercing bolt (semi-rare), iron ore (very rare), dwarven ring (very rare) |  |  |
| dworc fleshhunter |  | 35 → 40 |  | fire 110%, ice 110%, death 115% | bronze amulet (semi-rare) |  |  |
| dworc venomsniper |  | 30 → 35 |  | fire 115%, ice 113%, holy 80%, death 110% | seeds (very rare) |  |  |
| dworc voodoomaster |  | 50 → 55 |  | fire 115%, ice 110%, holy 70%, death 110% | bronze amulet (semi-rare), health potion (rare) |  | poison storm 6-18 → 8-25 (wiki 7.72-era 5-20, 2010 0-25) |
| efreet |  | 300 → 410 | −fire, −energy, −poison | energy 40%, earth 90%, fire 10%, ice 105%, holy 108%, death 80% | royal spear (common), jewelled belt (common), seeds (semi-rare), green piece of cloth (rare), noble turban (rare), magma monocle (rare), strong mana potion (semi-rare) |  |  |
| elder beholder |  |  |  | energy 80%, fire 110%, ice 70%, death 70% | small flask of eyedrops (common), elder beholder tentacle (common), giant eye (semi-rare), sniper arrow (semi-rare), strong mana potion (semi-rare), terra rod (rare), small emerald (very rare) |  |  |
| elephant |  |  |  | physical 75%, energy 110%, ice 80% |  |  |  |
| elf |  |  |  | holy 80%, death 110% | gold coin (common), plum (common), plate shield (common), heaven blossom (rare), elvish talisman (rare) | red apple, brass shield |  |
| elf arcanist |  |  | −fire, −energy, −poison | energy 80%, fire 50%, holy 110%, death 80% | gold coin (common), elvish talisman (common), elven astral observer (common), health potion (semi-rare), strong mana potion (semi-rare), holy orchid (rare) | staff, bowl |  |
| elf scout |  |  |  | holy 80%, death 110% | elven scouting glass (common), elvish talisman (semi-rare), heaven blossom (rare), elvish bow (very rare) |  |  |
| Fernfang |  | 400 → 600 | −poison | earth 50% | wooden whistle (rare), book of prayers (always) |  |  |
| Ferumbras | 28000 → 35000 | 9999 → 12000 | −fire | fire 10% | Ferumbras' hat (always) |  |  |
| fire devil |  | 110 → 145 |  | physical 105%, energy 70%, earth 80%, ice 120%, holy 110%, death 80% | small pitchfork (common), wand of dragonbreath (very rare) | pitchfork |  |
| fire elemental |  |  | +death | ice 125% |  |  |  |
| flamethrower |  |  | +ice, +holy, +death | drown 0% |  |  |  |
| flamingo |  |  |  |  | downy feather (common) |  |  |
| frost troll |  |  |  | energy 110%, earth 110%, fire 50%, holy 90%, death 115% | frosty ear of a troll (common) |  |  |
| gargoyle |  |  | −fire | physical 60%, fire 110%, death 60% | potato (semi-rare), shiny stone (semi-rare), strawberry (semi-rare), stone wing (semi-rare), piece of marble rock (very rare) | studded club, meat, ham |  |
| gazer |  |  |  | energy 89%, fire 110%, ice 80% |  |  |  |
| General Murius |  | 300 → 450 |  |  | dwarven helmet (rare), minotaur horn (always), minotaur leather (always) |  |  |
| ghost |  |  | +death | drown 0% | ghostly tissue (semi-rare), white piece of cloth (rare) |  |  |
| ghoul |  |  | −poison, +death | energy 70%, earth 80%, ice 90%, holy 125%, drown 0% | rotten piece of cloth (common), ghoul snack (semi-rare), brown piece of cloth (rare), pile of grave earth (rare) | brass helmet |  |
| giant spider |  |  | −fire | energy 80%, fire 110%, ice 80% | poison arrow (common), spider silk (rare), strong health potion (rare), lightning headband (very rare) |  | attack added: stalagmite 40-70 (poison, 8.11) |
| goblin |  |  |  | energy 80%, earth 112%, holy 80%, death 110% | goblin ear (common) |  |  |
| green djinn |  | 190 → 215 | −fire, −energy, −poison | physical 80%, energy 50%, fire 20%, ice 110%, holy 113%, death 80% | royal spear (semi-rare), dirty turban (rare), mana potion (rare), green piece of cloth (rare), wand of inferno (very rare) |  |  |
| Grorlam | 2700 → 3000 | 1600 → 2400 | +invisible | energy 80% |  |  |  |
| hero |  |  | −fire, −energy, −poison | physical 70%, energy 60%, earth 50%, fire 70%, ice 90%, holy 50%, death 120% | scroll of heroic deeds (common), small notebook (common), sniper arrow (common), red piece of cloth (semi-rare), great health potion (rare), piggy bank (very rare) |  |  |
| hunter |  |  |  | physical 110%, holy 80% | hunter's quiver (common), poison arrow (common), wolf trophy (very rare), lion trophy (very rare), sniper gloves (very rare), deer trophy (very rare) | leather legs, leather helmet |  |
| hydra | 2250 → 2350 |  |  | physical 105%, energy 110%, ice 50%, holy 70% | cucumber (common), hydra head (common), strong mana potion (very rare) | meat | hot water wave 100-200 → 100-250, ice (wiki 7.72-era 0-180, 2010 100-250); attack added: ice missile 71-153 (ice, 8.11) |
| kongra |  | 110 → 115 |  | energy 95%, earth 90%, fire 80%, ice 115%, death 105% | kongra's shoulderpad (common), health potion (semi-rare), ape fur (rare) |  |  |
| larva |  |  |  | energy 90%, fire 110%, ice 105% |  |  |  |
| lich |  |  | −fire, +death | energy 20%, holy 110% | strong mana potion (semi-rare), lightning boots (rare) |  |  |
| lion |  |  |  | earth 80%, ice 115%, holy 80%, death 108% | lion's mane (rare) |  |  |
| lizard sentinel |  | 105 → 110 |  | energy 90%, fire 110%, ice 80% | hunting spear (semi-rare), lizard leather (semi-rare), health potion (rare), lizard scale (rare) |  |  |
| lizard snakecharmer |  | 200 → 210 |  | physical 120%, energy 80%, fire 110%, ice 80% | lizard leather (semi-rare), lizard scale (rare), mana potion (very rare) |  |  |
| lizard templar |  | 145 → 155 |  | energy 80%, fire 110%, ice 90% | lizard leather (semi-rare), health potion (rare), lizard scale (rare) |  |  |
| magicthrower |  |  | +ice, +holy, +death | drown 0% |  |  |  |
| Mahrdis |  |  | −poison, +death | energy 80%, earth 80%, ice 110% | great health potion (rare), mini mummy (very rare) |  |  |
| marid |  | 300 → 410 | −fire, −energy, −poison | energy 40%, earth 90%, fire 10%, ice 105%, holy 80%, death 108% | royal spear (common), blue rose (semi-rare), strong mana potion (semi-rare), blue piece of cloth (semi-rare), noble turban (rare), seeds (rare), magma monocle (rare) |  |  |
| merlkin | 230 → 235 | 135 → 145 | −energy | energy 90%, fire 80%, ice 115%, holy 90%, death 105% | banana sash (common), mana potion (rare), ape fur (rare) |  |  |
| mimic | 29 → 30 | 18 → 0 | +fire, +energy, +poison, +physical, +life_drain, +ice, +holy, +death | drown 0% |  | gold coin, cherry | melee attack 9 → 0 (maxdmg 0) |
| minotaur |  |  |  | fire 80%, ice 110%, holy 90%, death 110% | minotaur horn (semi-rare), minotaur leather (rare) | leather legs, chain helmet |  |
| minotaur archer |  |  |  | fire 80%, ice 110%, holy 90%, death 105% | broken crossbow (common), piece of archer armor (common), piercing bolt (common), minotaur leather (common), minotaur horn (common) | leather legs, leather helmet | pushable False → True |
| minotaur guard |  |  |  | fire 80%, ice 110%, holy 90%, death 110% | minotaur horn (common), piece of warrior armor (common), minotaur leather (rare), health potion (common), strong health potion (very rare) | meat, leather legs, hatchet, chain legs |  |
| minotaur mage |  |  | −energy | energy 80%, earth 80%, ice 110%, holy 90%, death 110% | minotaur leather (common), minotaur horn (semi-rare), taurus mace (rare), purple robe (rare), mana potion (very rare) | knife, dead snake, combat knife, chain legs, brass armor |  |
| monk |  |  |  | physical 110%, holy 50%, death 50% | rope belt (common), safety pin (common), book of prayers (common) |  |  |
| Morgaroth |  |  | −energy | energy 20%, ice 105% | chain bolter (rare), dark lord's cape (rare), dragon robe (rare), fireborn giant armor (rare), great shield (rare), molten plate (rare), Morgaroth's heart (rare), obsidian truncheon (rare), royal crossbow (rare), the devileye (rare), the ironworker (rare), the stomper (rare) |  |  |
| Morguthis |  |  | −poison, +death | physical 80%, energy 75%, earth 110%, fire 75%, holy 120% | great health potion (rare), mini mummy (very rare), assassin star (very rare) |  |  |
| mummy |  |  | +death | ice 80%, holy 125%, drown 0% | flask of embalming fluid (common), gauze bandage (common), yellow piece of cloth (rare), mini mummy (very rare) |  |  |
| necromancer |  |  | −life_drain | physical 105%, energy 80%, fire 105%, holy 105%, death 50%, drown 0% | poison arrow (common), book of necromantic rituals (common), strong mana potion (semi-rare), necromantic robe (rare), spellbook of warding (very rare), noble axe (very rare) |  |  |
| Necropharus |  | 700 → 1050 |  |  | soul stone (always) |  |  |
| Omruc |  |  | −poison, +death | energy 105%, earth 80%, fire 80%, ice 105%, holy 110% | onyx arrow (common), great health potion (common), mini mummy (rare), hammer of wrath (very rare) |  |  |
| orc |  |  |  | energy 80%, earth 110%, holy 90%, death 110% | old and used backpack (common), orc leather (common), orc tooth (very rare) |  |  |
| orc berserker |  |  | −poison | energy 85%, earth 110%, holy 90%, death 110% | hunting spear (semi-rare), orc tooth (semi-rare), orcish gear (semi-rare) |  |  |
| orc leader |  |  |  | energy 80%, earth 110%, holy 80%, death 110% | skull belt (common), orc leather (common), brown mushroom (common), orc tooth (common), royal spear (rare), health potion (very rare) | meat |  |
| orc rider |  |  |  | energy 80%, earth 110%, holy 90%, death 110% | orc leather (common), orc tooth (rare), warwolf fur (rare) |  |  |
| orc shaman |  |  | −energy, −poison | energy 50%, earth 110%, holy 90%, death 105% | shamanic hood (common), broken shamanic staff (common), orc leather (common), orc tooth (rare) |  |  |
| orc spearman |  |  |  | energy 80%, earth 110%, holy 80%, death 110% | orc leather (common), orc tooth (very rare) |  |  |
| orc warlord |  |  | −fire | energy 80%, earth 110%, fire 20%, holy 90%, death 105% | orc leather (common), skull belt (common), broken helmet (common), orc tooth (common), hunting spear (common), health potion (rare), gold ring (very rare), magma boots (very rare), amazon armor (rare), amazon shield (rare) | meat |  |
| orc warrior |  |  |  | energy 70%, earth 110%, holy 90%, death 110% | broken helmet (common), orc leather (common), skull belt (common), orc tooth (rare), studded club (rare) |  |  |
| Orshabaal |  | 9999 → 10000 |  | death 50% |  |  |  |
| panda |  |  |  | fire 110% | bamboo stick (common) |  |  |
| pig |  |  |  |  | pig foot (semi-rare) |  |  |
| plaguethrower |  |  | +ice, +holy, +death | drown 0% |  |  |  |
| poison spider |  |  |  | fire 110% | poison spider shell (common) |  |  |
| polar bear |  |  |  | energy 105%, fire 90%, ice 80%, death 110% | polar bear paw (common) |  |  |
| priestess |  |  | −fire, −energy, −poison | physical 105%, earth 30%, fire 60%, holy 110%, death 90% | black hood (common), dark rosary (common), cultish robe (semi-rare), mana potion (rare), piggy bank (very rare) |  |  |
| Rahemos |  |  | −fire, −energy, +ice, +death | physical 140%, energy 5%, fire 5% | great mana potion (common), mini mummy (very rare), necrotic rod (very rare) |  |  |
| rat |  |  |  | earth 75%, ice 110%, holy 90%, death 110% |  | worm |  |
| Red Butterfly |  |  |  |  |  |  | illusionable True → False |
| rotworm |  |  |  |  | lump of dirt (common) | legion helmet, katana, copper shield |  |
| scarab |  |  |  | physical 85%, energy 90%, fire 118%, ice 80% | piece of scarab shell (common) | heavy machete, arrow |  |
| scorpion |  |  |  | energy 80%, fire 110%, ice 110% | scorpion tail (semi-rare) |  |  |
| serpent spawn |  | 2000 → 3050 |  | energy 110%, fire 110%, ice 80% | onyx arrow (common), great mana potion (common), snake skin (common), winged tail (semi-rare), crown armor (rare), mercenary sword (rare), noble axe (rare), warrior helmet (rare), spellbook of mind control (very rare), swamplair armor (very rare) | fire sword, dragon scale mail, book |  |
| sheep |  |  |  | fire 105% | wool (common) |  |  |
| shredderthrower |  |  | +ice, +holy, +death | drown 0% |  |  |  |
| sibang |  | 100 → 105 |  | fire 75%, ice 115%, holy 90%, death 105% | banana sash (semi-rare), ape fur (rare) |  |  |
| skeleton |  |  | −poison, +death | holy 125%, drown 0% | pelvis bone (common) |  |  |
| skunk |  |  |  |  | bulb of garlic (common), skunk tail (rare) |  |  |
| slime |  |  |  | energy 110%, fire 110%, ice 80% |  |  |  |
| slime2 |  |  |  | energy 110%, fire 110% |  |  |  |
| smuggler |  |  |  | physical 105%, death 105% | raspberry (semi-rare), deer trophy (very rare) | meat |  |
| snake |  |  |  | energy 80%, fire 110%, ice 110% |  |  |  |
| spider |  |  |  | fire 120% | spider fangs (rare) |  |  |
| spit nettle |  |  | −life_drain | fire 110%, ice 80% | nettle spit (common), seeds (semi-rare), nettle blossom (semi-rare), stone herb (very rare) |  |  |
| stalker |  |  |  | physical 120%, holy 105%, death 90% | miraculum (semi-rare) | leather legs |  |
| stone golem |  |  | −fire | physical 50%, energy 85%, fire 80%, ice 110%, death 80%, drown 0% | sulphurous stone (common), iron ore (semi-rare), ancient stone (rare), piece of marble rock (rare), shiny stone (rare) | torch, steel shield, scale armor |  |
| swamp troll |  |  |  | earth 85%, fire 105% | spear (common), swamp grass (rare), troll green (very rare) |  |  |
| tarantula |  |  |  | energy 90%, fire 115%, ice 110% | tarantula egg (common) |  |  |
| terror bird |  |  |  | energy 80%, earth 110%, fire 110%, ice 80%, death 105% | terrorbird beak (common), colourful feather (common), health potion (semi-rare), seeds (semi-rare) |  |  |
| Thalas |  |  | +death | energy 80%, fire 110%, ice 110%, holy 120% | stealth ring (rare), great health potion (rare), mini mummy (very rare) |  |  |
| The Evil Eye | 1100 → 1200 | 500 → 750 |  |  | beholder's eye (always) |  |  |
| The Halloween Hare |  |  | +ice, +holy, +death | drown 0% |  |  |  |
| The Horned Fox |  | 200 → 300 |  |  | piercing bolt (semi-rare), nose ring (always) |  |  |
| The Old Widow | 3550 → 3200 | 2800 → 4200 | −fire | fire 80% | spool of yarn (always), bloody edge (very rare), dreaded cleaver (very rare) |  | melee max 611 → 701 (attack 95 → 109; wiki 7.72-era 0-570, 2010 0-700) |
| tiger |  |  |  | ice 110%, death 110% | striped fur (common) | ham |  |
| troll |  |  |  | energy 75%, earth 110%, holy 90%, death 110% | bunch of troll hair (rare) |  |  |
| valkyrie |  |  |  | physical 110%, fire 90%, ice 90%, holy 95%, death 105% | protective charm (common), girlish hair decoration (common), hunting spear (common), health potion (very rare) |  |  |
| vampire | 450 → 475 | 290 → 305 | +death | physical 65%, fire 110%, holy 125%, drown 0% | blood preservation (common), strong health potion (semi-rare), vampire teeth (semi-rare) |  | life drain 55-105 → 50-200 (wiki 7.72-era 50-100, 2010 50-200) |
| Vashresamun |  |  | −poison, +death | energy 80%, earth 80%, fire 80%, ice 80%, holy 110% | great mana potion (common), mini mummy (very rare) |  |  |
| war wolf |  |  |  | earth 80%, ice 110%, holy 90%, death 110% | wolf paw (rare), wolf trophy (very rare), warwolf fur (common) | meat |  |
| warlock | 3200 → 3500 |  | −poison, +ice | physical 105%, earth 5%, holy 108% | great health potion (common), great mana potion (common), assassin star (semi-rare), lightning robe (very rare), luminous orb (very rare), piggy bank (very rare) |  |  |
| wasp |  |  |  | fire 110% | honeycomb (semi-rare) |  |  |
| wild warrior |  |  |  | physical 105%, holy 90%, death 105% | egg (semi-rare) | meat |  |
| winter wolf |  |  |  | energy 105%, fire 90%, ice 80%, holy 90%, death 110% | winter wolf fur (common) |  |  |
| witch |  |  | −poison | physical 110%, earth 80%, death 105% | witch broom (semi-rare), fern (very rare), witch hat (very rare), stuffed toad (very rare) | cheese, broom |  |
| wolf |  |  |  | ice 110%, holy 70%, death 105% | wolf paw (rare) |  |  |
