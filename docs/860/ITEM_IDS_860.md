# 8.60 item ids

The map (`world/forgotten.otbm`), the scripts and the 7.72 / 8.0 catalogs all use the
7.72 / 8.0 client ids. The real 8.60 client does not: before 8.60 CipSoft deleted about
730 old ground variants and reused their slots (8.60 id 102 is a white flower, 236 a
strong health potion, 266 a health potion), and moved a few hundred other types. An 8.60
client shown a 7.72 id draws the wrong thing, and reads a count byte only when its own
`Tibia.dat` marks the id stackable, a liquid container or a splash. If the server and the
dat disagree on that byte, the client desyncs.

## How the shard handles it

`data/items/860/items.ron` is the 8.0 catalog with two changes:

- **`disguise: <8.60 id>`** on every type whose 8.60 id differs (1031 types). `disguise`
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

## How the ids were matched

`tools/items-860/build_items_860.py` regenerates the catalog from the client files:

| Step | Rule | Types |
|------|------|-------|
| identity | same id, identical sprites in the 7.72 / 8.0 and 8.60 clients | 6149 |
| sprite | another 8.60 id has identical sprites and is the same kind | 75 |
| vote | a type with the same name and kind matched in the steps above | 892 |
| partial | at least half the sprites shared, and the 8.60 name agrees | 4 |
| name | the 8.60 `items.xml` has this name for the same kind | 264 |
| fallback | same id if the kind agrees (17), else 8.60 dirt for grounds (16) or the first 8.60 id of that kind (34) | 67 |

"Kind" is ground, container, stackable, liquid container and splash: the flags that
change the wire format or the game rules. Sprites are compared by the hash of the
compressed sprite data, so items CipSoft only renamed still match.

The 67 fallbacks are mostly custom Sabrehaven types (ids 17100+) and a few 7.72 grounds
with no 8.60 equivalent (dry earth). The name and vote steps map deleted ground
variants to the 8.60 ground of the same name (all 7.72 grass variants show as 8.60
grass 4515), so some ground borders look plainer than on 7.72.

Inputs (not in the repository):

- 7.72 client: `Tibia.dat` / `Tibia.spr` (5089 items)
- 8.0 client (7475 items) and the extended 7.92 dat the 8.0 catalog ids come from
  (Sabrehaven 8.0 OTClient `things/792`, 17161 items)
- the real 8.60 client (11703 items)
- an `items.xml` keyed by 8.60 client ids, for names only (the TFS 1.8 downgrade's)

## Not done

- 8.1-8.60 items that are not in the 8.0 catalog (potions, the 8.1+ runes and
  equipment, about 4200 dat ids) have no catalog rows yet, so nothing can create them.
- A disguise in the 7.72 sense (one type shown as another) would need its target
  remapped as well; the 8.0 catalog has none.
