# NPC trade lists for 8.60

8.2 added the NPC trade window: say `trade` and the NPC opens a Buy/Sell list. On the
8.60 shard every existing NPC that trades on its 8.60 TibiaWiki page gets that window
with its 8.60 goods and prices. 7.72, 8.0 and 10.98 are unchanged: the files live in the
8.60 overlay (`data/versions/860/npc/`, see [DATA_OVERLAYS.md](DATA_OVERLAYS.md)).

## Source

TibiaWiki as it was during 8.60: for each NPC, the last revision of its page before
8.61 (2010-08-23), and the same for every page its `buys =` / `sells =` lists link to
(item pages for names, weights and flavour texts; rune pages for the rune words and the
8.6 per-rune price). The page and revision of each NPC are in the header of its overlay
script, and each shop line carries the wiki line it came from as a comment.

```
python3 tools/npc-trades-860/fetch_npc_wiki_2010.py OUT_DIR          # keep OUT_DIR out of the repo
python3 tools/npc-trades-860/build_npc_trades_860.py OUT_DIR \
    --tfs-860 <Remere's Map Editor>/data/860 [--report report.json]
```

The fetcher asks the MediaWiki API for one dated title at a time (redirects of 2010
followed, `Nah'bob` is `Nah'Bob`, a creature page falls back to `Name (NPC)`). The
generator is deterministic: it rewrites every file under `data/versions/860/npc/` from
the base scripts, the 8.60 item catalog and the saved pages. `--tfs-860` (TFS 8.60
`items.otb` + `items.xml`) is needed for the 8.1+ runes, which the catalog lists as
plain "spell rune" rows: their name is looked up in TFS and found through the 8.60
client id. Only ids come from TFS, never prices or lists.

The 159 NPC pages used have revisions from 2008-07-20 to 2010-08-12. 29 of them were
last edited before 8.6 (2010-06-30); that is what the wiki said during 8.60, and rune
prices come from the rune pages anyway.

## What the overlay changes

For an NPC with 8.60 goods, `data/versions/860/npc/scripts/<name>.lua` is the base
script with:

- `npc:shop({ items = ... })`, the 8.60 lists. "Sells" on the wiki is the window's `buy`
  price, "buys" is `sell`. A liquid is its container with the fluid as `subType` (mug of
  beer = mug 2880, subtype 3).
- a `trade` rule that opens the window (`openShop`), placed after the greeting, busy
  and vanish rules. Nothing else in the dialogue changes.
- the 7.72 talk trades removed: the rules that offer goods for a topic whose "yes"
  answer hands over an item for money (or takes one for money), and those answers.
  Otherwise the NPC would still sell its 7.72 goods at 7.72 prices next to the window
  (mana fluid at Xodet, weapons at Al Dee). Kept:
  - offers gated by a quest value (postman prices at the post offices, Hairycles'
    goods after the Banuta quest);
  - offers for goods the page lists but the window cannot sell (quest-gated, once only,
    keys, exchanges): Angus' and Mortimer's Explorer Society trades, the keys;
  - offers for an item that no 8.60 window trades at all, because a 7.72 quest may need
    it: the butterfly conservation kit and elven brooch (Angus, Mortimer), the elven
    poetry book (Elvith), silver dagger and combat knife (H.L.). Liquids and runes are not kept this way (8.1 replaced the
    fluids by potions, 8.6 sells runes per stack).

Catalogs with talk trades get a trimmed copy next to them,
`data/versions/860/npc/catalogs/<name>_860.lua` (`NpcCatalogs["<name>-860"]`), which the
8.60 scripts use; the base catalogs stay for 7.72 and for NPCs without a window. 17 are
trimmed: the rune, wand and furniture catalogs, `gen_post` and `explorer`. Free samples
(the first wand of vortex or snakebite rod) are not trades and stay.

## Paying and packing

The window spends the gold the player carries, never the bank account: it shows "the
money you have in your inventory" and fails "if you do not have enough money, space or
capacity" (TibiaWiki "NPC Trade" rev 289772). Bought "in backpacks", goods come in
backpacks (2854) and "each backpack costs 20 gp" (TibiaWiki "Updates/8.30" rev 267944),
whatever the NPC sells a backpack for. Both are `formulas.shop` (`ShopRules`); 10.98 keeps
the TFS rules (bank gold, the shop's own shopping bag). Scenarios: `crates/tfs-rust-parity/
sim/860/trade`.

## Mapping rules

- **Runes.** A list line whose link is a rune page (or a spell page while the line
  says "rune": then `<Title> Rune` / `<Title> (Rune)`) is found by its words
  (`rune_spell_name`), or for the 8.1+ runes through TFS. The price is the rune page's
  `runecost`: 8.6 made runes stack and NPCs sell them one rune at a time (sudden death
  108, great fireball 45, heavy magic missile 12), while the NPC pages still showed the
  price of a full rune (325, 180, 120). The window shows the rune's name.
- **Spell teachers.** A rune page priced at its `spellcost` is the spell, not the rune.
- **Items.** By what the 7.72 talk offers called the item (their keywords and the item
  in "Do you want to buy a mug of beer for %P gold?", this NPC's first, then any NPC's),
  then by catalog name (a 7.72 furniture package by the construction kit its
  description names), then as colour variants the NPC sold ("Tapestry" sells every
  tapestry, "Small Pillow" every small pillow), then by TFS name. Candidates are the
  plain line text, the link target and the item page's `name`, with "Picture
  (Portrait)" also tried as "portrait picture", and singular forms. A line found by none
  of these is tried by the item's other names: the line without a leading colour
  ("Grey Small Book" is what 7.72 Gorn sells as "small book"), the title the item page
  redirected to in 2010 ("Cough Syrup" is "Flask of Cough Syrup", rev 136747), and the
  shop name its notes give ("Large Trunk": "The name in shop is Trunk", rev 309499).
- **One name, several rows.** The row the 7.72 NPCs trade wins; else the row whose
  description shares the most words with the page's flavour text, or whose weight is
  the page's; rows with a quest description lose (the Femor Hills parcel, the notched
  crimson sword). An NPC buys every row it cannot tell apart, or every size of one
  thing (the three empty potion flasks).
- **Not window goods** (reported, not sold): spells (`lvl` / `level` lines and spell
  pages), promotion and blessings, seasonal goods (Christmas and Easter sections),
  quest-gated lines (`<ref>` notes, "only if", "rank", or an item page noting it "can
  only be purchased by" some players: Karl's Whisper Beer, rev 137807), "only once" lines, keys,
  exchanges (`=`), prices in vials or platinum, lines without a price.
- **Bundles.** "Arrows 30 gp per 10" is 3 gp each.
- **Wand of vortex "Free/500".** 500; the free first wand stays a talk rule.

## Result

159 NPCs get a window, 2,918 shop lines in all; 6,081 talk rules are removed. 39 of the
159 trade exactly what they traded in 7.72 at the same prices and only gain the window:
Anerui, Ashtamor, Azil, Bonifacius, Bruno, Chephan, Cornelia, Dane, Frodo, Gamel,
Hairycles, Hardek, James, Jimbin, Julian, Karl, Kroox, Lector, Maryza, Mirabell, Mugluf,
Pemaret, Quero, Romella, Rowenna, Sam, Scott, Shanar, Simon the Beggar, Talphion, Tokel,
Turvy, Ulrik, Urkalio, Velvet, Vera, Yanni, Yoem, Zaidal.

These 39 still need their overlay script. The goods are the same, but the base script
has no `npc:shop` list and no `trade` rule (no 7.72 script opens a window), and it still
carries the 7.72 talk offers, which the window replaces. Leaving them out would leave
these NPCs selling by talk only on 8.60.

Notable changes against 7.72: the magic shops (Xodet, Frans, Asima, Fenech, Rachel,
Shiriel, Sigurd, Tandros, Topsy, Alexander) sell potions and the 8.1 runes and wands,
take empty vials and potion flasks back for 5 gp, and no longer sell life and mana
fluids; Lily sells small health and antidote potions; Rookgaard's Al Dee, Dixi, Norma
and Obi trade the reduced 8.60 Rookgaard lists; the furniture shops sell 8.x kits and
decorations; the Djinn traders and many others buy the 8.1 elemental weapons.

## Unmatched names

None. The five lines left out before are now found through the item page (see *Mapping
rules*): Borkas' Large Trunk kit is the trunk kit (2794), Gorn's and Thomas' Grey Small
Book the 7.72 small book (2839), Padreia's Cough Syrup the flask of cough syrup (4828,
so Padreia now has a window). Karl's Whisper Beer (6106) is quest-gated by its item page
and stays out of the window; no 7.72 script sells it either.

## NPCs skipped

Traders by 7.72 talk whose 8.60 page has no window goods keep their base script:

- Spell teachers (their lists are spells): Asrak, Chatterbone, Duria, Eroth, Etzel,
  Faluae, Gregor, Gundralph, Helor, Lea, Marvik, Muriel, Myra, Ormuhn,
  Puffels, Rahkem, Razan, Shalmar, Smiley, Trisha, Ursula, Uso, Zoltan, and Maealil
  (spells and runes without prices).
- Promotion and blessings: Emperor Kruzak, Ishebad, King Tibianus, Queen Eloise; Edala,
  Humphrey, Kawill, Norf, Pydar.
- Keys only: Dermot (Fibula key), Shirith (Shadow Caves key), Skjaar.
- A Prisoner: no trade list on the page.

NPCs without a 2010 page (Grof, Tim and Walter the guards, Demon Skeleton) do not
trade.

All 37 have a 2010 page, and none lists goods the window can sell: spells, promotion and
blessings stay talk services in 8.60, Dermot's, Shirith's and Skjaar's keys are sold by
talk (a key is no window good), and A Prisoner trades nothing. Their base scripts are what
8.60 needs, so no overlay is written for them.

## Not done

- The window sells potions and 8.1+ runes, but nothing scripts using them yet
  ([ITEM_IDS_860.md](ITEM_IDS_860.md), *Not done*).
- Spell prices of the spell teachers and blessing prices are not checked against 8.60.
- The NPCs' `offer` replies still describe their 7.72 goods.
