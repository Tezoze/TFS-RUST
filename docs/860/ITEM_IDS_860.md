# 8.60 item ids

The map (`world/forgotten.otbm`), the scripts and the 7.72 / 8.0 catalogs all use the
7.72 / 8.0 client ids. The real 8.60 client does not: before 8.60 CipSoft deleted about
730 old ground variants and reused their slots (8.60 id 102 is a white flower, 236 a
strong health potion, 266 a health potion), and moved a few hundred other types. An 8.60
client shown a 7.72 id draws the wrong thing, and reads a count byte only when its own
`Tibia.dat` marks the id stackable, a liquid container or a splash. If the server and the
dat disagree on that byte, the client desyncs.

## How the shard handles it

The 8.60 catalog is the 8.0 catalog plus `data/versions/860/item_changes.ron`
([DATA_OVERLAYS.md](DATA_OVERLAYS.md)), with these changes:

- **`disguise: <8.60 id>`** on every type whose 8.60 id differs (986 of the 8.0 types). `disguise`
  is the catalog's "send the client this type" field, so every packet that goes through
  `ItemType::client_id` / `ItemDatabase::wire_id_for_server` sends the 8.60 id. Ids the
  client sends back go through `ItemDatabase::server_for_wire` (hotkey use, quick equip,
  shop) or are compared in wire space (`validate_item_sprite`, `map_has_client_type`).
- **Stackable from the 8.60 dat.** 61 types gain `Stackable`: the blank rune and every
  spell rune (8.60 runes stack). One custom Sabrehaven type loses it. Liquid containers
  and splashes already agreed.

Every type is sent as an id the 8.60 client has (at most 11703); the
`catalog_860_sends_8_60_client_ids` test checks this.

Creatures shown as items (`lookTypeEx`) are converted too (`login_out::wire_look_type_ex`).

- **The 8.1-8.60 items** (4969 rows), from the TFS 8.60 datapack. See below.
- **8.1-8.60 stats on 7.72 weapons and equipment** (127 rows). See below.
- **TibiaWiki as of 8.60 wins over TFS** where its infobox has a number. See below.

## How the ids were matched

`tools/items-860/build_items_860.py` regenerates `item_changes.ron` from the 8.0 catalog
and the client files. A 7.72 type that the 8.0 catalog already shows as another type (stair
451 as 469) is sent as that type's 8.60 id.

| Step | Rule | Types |
|------|------|-------|
| identity | same id, identical sprites in the 7.72 / 8.0 and 8.60 clients | 6149 |
| otb | the 7.72 type's TFS server id (7.72 `items.otb`) has this 8.60 client id in the TFS 8.60 `items.otb`, same kind | 434 |
| sprite | another 8.60 id has identical sprites and is the same kind | 19 |
| vote | a type with the same name and kind matched in the steps above | 789 |
| partial | at least half the sprites shared, and the 8.60 name agrees | 0 |
| name | the 8.60 `items.xml` has this name for the same kind | 18 |
| fallback | same id if the kind agrees (2), else 8.60 dirt for grounds (6) or the first 8.60 id of that kind (34) | 42 |

"Kind" is ground, container, stackable, liquid container and splash: the flags that
change the wire format or the game rules. Sprites are compared by the hash of the
compressed sprite data, so items CipSoft only renamed still match.

The otb step follows TFS's own server ids across the renumbering, so types that share
a name keep their own 8.60 id (each closed door direction, each shallow water border,
dry earth) instead of all voting onto one. The 42 fallbacks are mostly custom
Sabrehaven types (ids 17100+) and a few 7.72 grounds with no 8.60 equivalent. The name and vote steps map deleted ground
variants to the 8.60 ground of the same name (all 7.72 grass variants show as 8.60
grass 4515), so some ground borders look plainer than on 7.72.

Inputs (not in the repository):

- 7.72 client: `Tibia.dat` / `Tibia.spr` (5089 items)
- 8.0 client (7475 items) and the extended 7.92 dat the 8.0 catalog ids come from
  (Sabrehaven 8.0 OTClient `things/792`, 17161 items)
- the real 8.60 client (11703 items)
- an `items.xml` keyed by 8.60 client ids, for names only (the TFS 1.8 downgrade's)
- the 7.72 `items.otb` this repository used before the client-id catalog
  (`git show 0455e5c3:data/items/items.otb`)
- the TFS 8.60 `items.otb` ("OTB 3.20.20-8.60") and `items.xml`, as shipped in Remere's
  Map Editor `data/860`

## 8.1-8.60 items

Every 8.60 dat id that no 8.0 row sends, and that the TFS 8.60 `items.xml` names, gets a
row (4969). Its catalog id is the 8.60 id when no 8.0 row uses it (royal crossbow 8023),
else 20000 + the 8.60 id (strong health potion 20236, sent and received as 236).

- Server flags (group, blocking, pickupable, moveable, top order, ground speed, light)
  come from the TFS 8.60 `items.otb`. Stackable, liquid container and splash come from
  the 8.60 dat, so the count byte always matches the client.
- Attributes come from the TFS 8.60 `items.xml`: weight, description, armor, attack,
  defense, extra defense, element damage, absorbs (8.1 earth / ice / holy / death too),
  slot, weapon and ammo type, missiles (the 8.1-8.60 ones are now in `ShootEffect`),
  charges, decay, doors, beds, fields, floor changes.
- Ids inside attributes (`decayTo`, `rotateTo`, `transformEquipTo`, sleepers, ...) are TFS
  server ids and are turned into catalog ids; one that has no catalog row is dropped (1).
- A TFS type that already existed in 7.72 is not added again (32 such 8.60 ids), nor
  are dat ids with no sprites (45) or no TFS row (4).
- `EXTRA_ROWS_860` adds rows the steps above cannot: the 8.1 swimming water, 8.60 ids
  629-634 (catalog 20629-20634), walkable sea water in the 8.60 dat.
- TFS fields give damage per tick and a tick count; the row keeps the engine's 7.72
  total (`cycles` = damage x count, poison: damage). `durationMin`/`durationMax` (two
  rush-wood / magic-wall variants) keep the minimum.

The values are the TFS datapack's, not checked one by one against TibiaWiki.

## 8.1-8.60 stats on 7.72 weapons and equipment

The Winter Update 2007 (8.1) reworked existing equipment: elemental weapons (fire sword
35 became 24 + 11 fire), weapon extra defense, protection on every element (might ring
25% physical/magic/life drain became 20% on all), and the rods and wands were renamed and
re-elemented (quagmire rod is the terra rod, earth missile, range 3). The 8.0 catalog has
the 7.72 values, so for every weapon or piece of equipment the build takes from its
TFS 8.60 row (the same TFS server id; a 7.8-8.0 type, which the 7.72 items.otb lacks, is
found through the 8.60 id it is sent as, when the TFS name agrees):

- the name (Remere's editor labels such as "(faster regeneration)" are dropped),
- extra defense, armor, skill and magic level bonuses, element damage, all absorbs
  (`absorbPercentMagic` is spelled out as every magic element, its TFS 8.60 meaning),
- attack and defense of melee weapons only. Distance weapons and ammunition keep their
  7.72 / 8.0 attack and hit chance, which the distance formulas expect (TFS differs on
  5 attacks, e.g. poison arrow 10 vs 23, and 2 hit chances),
- missile and range of wands and rods, and the range of throwing weapons (8.1: spear
  6 -> 3).

Weight, decay, charges, regeneration and speed keep their 7.72 values: TFS uses other
units or approximations there. 127 rows change; `--stats-log FILE` writes every change.
The engine side is gated on 8.1 (`MechanicsProfile::weapon_element_damage` and
`weapon_extra_defense`), so 7.72 and 8.0 are unchanged.

## TibiaWiki as of 8.60

TFS 8.60 got many values wrong, and no CipSoft 8.60 server data exists (the 8.60 client
holds no item stats). The closest record is TibiaWiki during 8.60:
`tools/items-860/fetch_wiki_2010.py OUT_DIR` saves, for every pickupable or equipment
name in the catalog, the last revision of its page before 8.61 (2010-08-23), plus
today's revision. `build_items_860.py --wiki-2010 OUT_DIR` then applies the 2010
infobox: weight, attack, element, defense, extra defense, armor, range, hit chance,
protection, and skill, magic level and speed bonuses.

- A field is left alone where catalog rows of the same name disagree (the page cannot
  say which one it describes), and where today's page agrees with the catalog against
  the 2010 page (the 2010 value was corrected later).
- Names: when the 8.60 page still has the 7.72 / 8.0 name, the catalog keeps it
  (beholder helmet and shield: bonelord is 8.61; daramanian axe, mace and waraxe).
- TFS speed bonuses are in points; the catalog counts levels like the client ("speed
  +10"), so TFS values are halved.

Of the 683 weapon and equipment rows, 635 agree with the 8.60 wiki on every number it
gives, 6 keep a value the wiki later corrected, and 37 have no 8.60 page with numbers
(mostly quest and rare items shown as "?" in 2010); those keep the TFS 8.60 values.

## Not done

- The new items exist, but nothing scripts them yet: potions, the 8.1+ runes and
  wands / rods need actions, spells and `weapons.xml`-style level and vocation rules,
  and no NPC trade list names them. Creature loot does on 8.60
  ([MONSTERS_860.md](MONSTERS_860.md)).
- A disguise in the 7.72 sense (one type shown as another) would need its target
  remapped as well; the 8.0 catalog has none.
