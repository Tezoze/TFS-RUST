# 8.60 houses, marriage, Island of Destiny and the new NPCs

Content for the 8.60 shard that the 7.72 map lacks the places for. Every script is keyed on
items, towns and NPC names, so it works once a newer map has them. Sources are TibiaWiki
revisions before 2010-08-23 (fetched with the MediaWiki API), cited per rule; later pages
are used only where marked.

## Houses (7.9)

`data/versions/860/scripts/actions/other/`:

| File | Rule | Source |
|------|------|--------|
| `construction_kits.lua` | A kit or furniture package turns into its furniture only on a house square; elsewhere (backpack, depot, street) it sparks (blockhit). The 7.72 packages plus the 7.9-8.5 kits the 8.60 furniture shops sell: armor rack, weapon rack, oven, bookcase, chimney, crystal table, snowman package, lizard weapon rack, dragon statue, dragon throne | "Furniture Package" rev 136978, "Furniture" rev 170660, item pages (Armor Rack rev 309451, Weapon Rack 309495, Oven 204287, Bookcase 309447, Chimney 309452, Crystal Table 210959, Lizard Weapon Rack 274718, Dragon Throne 274919, Snowman Package 279742) |
| `windows.lua` | Using a shutter window opens or closes it. A window whose square, or the square north or west of it, is a house square can only be used from inside that house | Updates 7.9 (news 433/437: "shutters that can be closed from inside"), "Windows" rev 226215; the neighbour rule is TFS 8.60's |
| `bed_modification_kits.lua` | A red, green, yellow or blue kit used on a free bed in a house recolours both halves and is used up; not on cots, straw mats or hammocks. Blue gives the plain bed | "Bed Modification Kit" rev 271735; the colour-to-id pairing is TFS 8.60's |

The kit-to-furniture ids come from each kit's description in the 8.60 catalog; a rotatable
piece starts at its first facing (TFS `wrapableto` used for the pairing only). Wrapping
furniture back into a kit is not an 8.60 feature: no 2010 page names one ("once turned into
furniture, you can't pick the item up anymore"), so it is not added. The 7.72 map has no
shutter windows and no 8.x furniture; the scripts act on the 8.60 catalog ids.

Tests: `crates/tfs-rust-core/src/houses_860_tests.rs`.

## Marriage (8.5)

`data/versions/860/npc/lib/marriage.lua` (shared actions), `npc/scripts/lynda.lua`,
`npc/scripts/brewster.lua`.

- **Ceremony** ("Marriage" rev 308874). The transcript there is Lynda's 7.72 ceremony, so
  the 8.60 Lynda keeps every 7.72 line and adds the rules: each partner needs a Wedding Ring
  (3004) and a Wedding Outfit Box (9586, "Needed to get married.", rev 246888). On "marriage"
  a partner without them hears the later Lynda line (rev 552953, 2014) and the ceremony does
  not start; a married character is told so (the shard's own line). The first partner's vow
  is stored (storage 8501) and waits 15 minutes (the shard's own limit). When the second
  partner names the first ("my heart belongs to Name") and says yes, both rings become
  Engraved Wedding Rings (9585) reading "Name & Name forever - married on 21 Dec 2026."
  ("Engraved Wedding Ring" rev 259376; date as on written documents), both boxes are taken,
  and storage 8500 of each holds the other's character id. If anything is missing, Lynda
  gives her 7.72 refusal. No level or premium is needed, one spouse at a time.
- **Divorce** at Brewster (5,000 gold, paid from the gold carried, not the bank; his lines are the page's transcript, said to a woman;
  a man hears the offer without the "pretty lady" sentence). Both Engraved Wedding Rings
  become Broken Wedding Rings (9593, rev 255970) and the bond ends. A spouse who is offline
  finds the ring broken the next time he talks to Lynda or Brewster (the lib reads his
  spouse's storage from the database). Brewster's line when it is done and his answer to an
  unmarried character are the shard's own.
- `item:setAttribute(ITEM_ATTRIBUTE_DESCRIPTION, text)` now sets an item's own look line
  (saved with the item); an empty text removes it.

Not done, with the reason:

- Llathriel (Ab'Dendriel, rev 318620) and Ferus (Kazordoon, rev 318621) also wed, but no
  2010 page records their dialogue (Ferus' 2015 transcript is the later reworked ceremony).
- Lugri's divorce (10,000 gold): no 2010 lines.
- The Newly Wed outfits: the outfit list (`data/XML/outfits.xml`) is shared by every version
  and has no 8.x outfits.
- Meluna (honeymoon island for a day, "Meluna" rev 318600) and the priests' "meluna" trip:
  no 2010 answer texts and no map.

Tests: `crates/tfs-rust-core/src/lua/marriage_860_tests.rs` (ceremony and divorce on a test
world), `crates/tfs-rust-lua/tests/npcs_860.rs`.

## Rookgaard, the Oracle and the Island of Destiny (8.2, 8.40, 8.53)

`data/versions/860/npc/scripts/the_oracle.lua`, `npc/lib/destiny.lua`.

- **Levels 8-9 only** ("The Oracle" rev 317810: "The Oracle only teleport players who are
  level 8 or 9"; "Rookgaard" rev 314961: "if you reach level 10 on the island, you will have
  to stay"). She greets only levels 8 and 9. Below 8 she keeps her 7.72 answer ("CHILD!
  COME BACK WHEN YOU HAVE GROWN UP!"). The 2010 pages record no answer to level 10 or
  higher (the brief asked for it: absent; today's page says she "will only speak to
  characters that are level 8 or 9"), so she stays silent.
- **Island of Destiny** ("Island of Destiny" rev 299261, Updates 8.2). When the map has a
  town named "Island of Destiny", "yes" leads to "I WILL BRING YOU TO THE ISLAND OF DESTINY
  AND YOU WILL BE UNABLE TO RETURN HERE! ARE YOU SURE?" (the later "The Oracle/Transcripts"
  rev 707701, the 8.2 dialogue) and "yes" again sends the player to that town's temple and
  makes it his home. Without that town (the 7.72 map) she keeps the 7.72 choice of town and
  vocation.
- **Bank cap**: 1,000 gold in a junior account (already done, [BANK_860.md](BANK_860.md)).
- **1,000 gold to the mainland** (8.40): "Captain Kurt" rev 319685 says he "will not allow
  you to leave the Island of Destiny with more than 1000 gold on your character". Not done:
  Captain Kurt has no 2010 dialogue, destinations or prices.
- **Vocation NPCs** (Knight Hykrion rev 319686, Druid Yandur rev 186498, Sorcerer Estrella
  rev 174241, Paladin Narai rev 174240: each "can make any character with no vocation" a
  knight, druid, sorcerer or paladin) and the level 9 messages and dungeon exits of the
  island page: not done. No 2010 (or later) transcript exists for these NPCs, and the
  dungeon rule needs the island's squares. A map that adds the island therefore also needs
  these NPCs before the Oracle's trip is useful.

## New NPCs and spawn entries

Added to `data/versions/860/npc/scripts/` (not in the 7.72 data). Each still needs a spawn
on a map that has its place; positions below are the 2010 wiki's map links where it gives
one (`Mapper?coords=X.x,Y.y,Z` is x = 256 X + x, y = 256 Y + y; Znozel's tibiamap link
decodes to the position).

| NPC | What | 2010 page | Place |
|-----|------|-----------|-------|
| Naji | banker | rev 258987 | Thais depot |
| Finarfin | banker | rev 249275 | Ab'Dendriel depot, below ground |
| Jefrey | banker | rev 192170 | Liberty Bay depot |
| Jessica | jeweller (trade window) and banker | rev 318364, transcript rev 300840 | Svargrond, 32299, 31136, 7 |
| Murim | banker and postman (trade window) | rev 281711, transcript rev 281740 | Farmine, south of the depot |
| Paulie | banker (junior accounts) | rev 318288 | Rookgaard, 32107, 32195, 7 |
| Raffael | equipment shop (trade window) and banker | rev 214101 | Island of Destiny |
| Znozel | banker | rev 298083 | Yalahar, Inner City, 32824, 31248, 7 |
| Henricus | Blessing of the Inquisition | rev 281412, rev 270860 | Thais jail: the page's link is 32320, 32276, 7, and he is "down one floor" |

A spawn entry in `data/world/spawns.xml` (the NPC name in lower case, as the loader expects):

```xml
<spawn centerx="32299" centery="31136" centerz="7" radius="2">
	<npc name="jessica" x="0" y="0" z="7" spawntime="60" direction="2" />
</spawn>
```

The bankers' dialogue: [BANK_860.md](BANK_860.md). Henricus offers all five blessings for
5.5 times the 8.41 price of one (11,000 to level 30, 1,100 x (level - 20) to 119, 110,000
from 120) once quest value 8200 is set; that is the end of The Inquisition Quest, which is
not in the data, so no script sets it yet. His greeting is the later transcript's (rev
536292); the rest are the 7.72 blessers' lines or the shard's own, as marked in the script.

Appearances of the new NPCs come from the TFS 8.60 datapack (looks only; the wiki gives
none).
