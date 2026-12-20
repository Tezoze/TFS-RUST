# Tibia updates 7.8 – 8.60: features to implement or gate by version

How this was researched (December 2026):

- **Main source: TibiaWiki (Fandom).** I read the raw wikitext of every `Updates/<ver>` page through the MediaWiki API (`https://tibia.fandom.com/api.php?action=parse&page=Updates/<ver>&prop=wikitext`) and the timeline on the `Updates` page. The page names are `Updates/7.8`, `7.81`, `7.82`, `7.9`, `7.92`, `8.00`, `8.10`, `8.11`, `8.20`, `8.21`, `8.22`, `8.30`, `8.31`, `8.40`, `8.41`, `8.42`, `8.50`, `8.51`, `8.52`, `8.53`, `8.54`, `8.55`, `8.56`, `8.57`, `8.60`, `8.61` and `8.62`. Short forms such as `Updates/8.0` redirect to them.
- **Spells and items.** I filtered the `implemented =` field over every page in `Category:Spells`, `Potions`, `Ammunition`, `Throwing Weapons`, `Wands`, `Rods`, `Runes`, `Rune Spells`, `Bows`, `Crossbows`, `Containers`, `Tools`, `Rings` and `Amulets and Necklaces`. Spell levels and mana costs are the values on the wiki today. They may differ from what they were in 8.x.
- **Second source: TibiaWiki BR** (`https://www.tibiawiki.com.br/wiki/Updates/<ver>`; the page `Atualizações` does not exist, and the index is `Updates e Patches`).
- **Official tibia.com news articles,** read through Wayback Machine copies (`https://www.tibia.com/news/?subtopic=newsarchive&id=<id>`). tibia.com blocks direct fetching with Cloudflare. These are the primary sources that the wiki pages cite, and they often add mechanic details the wiki leaves out.
- **Protocol notes are NOT on TibiaWiki.** TibiaWiki does not document packets. Where I give a protocol gate, it comes from OTClient's version-feature table (`https://github.com/edubart/otclient/blob/master/src/client/game.cpp` `Game::setClientVersion`, `protocolgameparse.cpp`, `protocolcodes.cpp`). Lines marked **[OTC]** come from that table. Lines marked **[inferred]** are my reading of which packets a feature the wiki describes would need. Check those against a real 7.9/8.2/8.3/8.6 client capture.

Versions between 7.72 and 8.60, in Fandom's order: 7.8, 7.81, **7.82**, 7.9, 7.92, 8.0, 8.1, 8.11, 8.2, 8.21, 8.22, 8.3, 8.31, 8.4, 8.41, 8.42, 8.5, **8.51**, 8.52, 8.53, 8.54, 8.55, **8.56**, 8.57, 8.6. The three in bold are minor client patches.

### OTClient protocol feature table, 7.8–8.60 (all gates in this range)

| version >= | OTClient feature flags |
|---|---|
| 780 | GamePlayerAddons, GamePlayerStamina, GameNewFluids, GameMessageLevel, GamePlayerStateU16, GameNewOutfitProtocol |
| 790 | GameWritableDate |
| 840 | GameProtocolChecksum (adler32), GameAccountNames (account name is a string), GameDoubleFreeCapacity (capacity is a u32), message-mode table renumbered (NPC modes, RVR at 9–11) |
| 841 | GameChallengeOnLogin (server sends a challenge timestamp+random on game login), GameMessageSizeCheck, TileAddThing carries a stackpos byte |
| 850 | GM-actions packet sends 20 violation reasons (23 at 840, 32 before) |
| 854 | GameCreatureEmblems (guild-war emblem byte in creature packet); "unpass" byte in known-creature packet |
| 860 | GameAttackSeq (attack/follow packets carry a u32 sequence) |

OTClient has no separate gates for 8.0, 8.1, 8.2 or 8.3. It only implements 7.40–7.72, 7.8–7.92, 8.0–8.31 (as one table) and 8.40 and later. Protocol differences inside 8.0–8.31 (for example the NPC trade window in 8.2, or account names in 8.3) are therefore **not** shown by this table.

---

## 7.8 — August 1, 2006 — Summer Update 2006

### Engine / mechanics
- **Loot protection.** For 10 seconds after a kill, only the character who dealt the most damage (or members of their party, per news 399) can open or move the corpse.
- **Spawn blocking** only affects the floor the character is on.
- **Stamina added.** It starts at 56 h and is shown in the skill window. In the last 14 h, monsters give half experience. At 0 there is no experience. It is only used up while gaining experience (training or making runes does not use it). It regenerates offline at 1 min per 2 min logged out. Source: news 394.
- **Skinning (Obsidian Knife) and dusting (Blessed Wooden Stake)** on certain corpses. When released it only worked on the corpse's second stage (after 10 s). Products: Minotaur, Lizard, Green and Red Dragon leather; Hardened Bone; Perfect Behemoth Fang; Vampire Dust; Demon Dust.
- **Boat and carpet captains can serve several players.** "Please bring me to <city>" travels at once if the captain is busy talking to someone else (premium only).
- **Outfit addons (premium).** Premium players get 15 outfits. The 4 basic outfits were redrawn, and 11 premium outfits exist (8 of them new). Some outfits and both addons are unlocked through quests or NPCs.

### Protocol / client
- **Hotkeys can hold objects.** They can be set to use the item on yourself, on your current target, or with crosshairs. This is client-side; the server receives use-with-creature or use-with-position.
- **Runes can be aimed at creatures and players from the battle window** (use item on a creature by its id).
- **Client options:** show a speaker's level in the console (talk packets carry the level; [OTC] GameMessageLevel at 780), and an ambient-light brightness setting (client only).
- [OTC] At 780: addons byte in the outfit; stamina in the player stats; new fluid colour ids (GameNewFluids); player icons are a u16 (GamePlayerStateU16); new outfit-window protocol (GameNewOutfitProtocol).

### Items
- Skinning and dusting tools: Obsidian Knife, Blessed Wooden Stake.
- New containers: Key Ring, Beach Bag/Backpack, Pirate Bag/Backpack, Jewel Case, Armor/Weapon Rack, Rum Cask.
- New tools: Fire Bug, Juice Squeezer, Light Shovel and others.
- Crossbow: Arbalest.
- Pirate and quest equipment, for example Helmet of the Deep.

### Content (summary)
- The Shattered Isles (Vandura with the new hometown Liberty Bay, Meriana, Treasure Island, Forbidden Islands with Goroma, Ramoa, Talahu, Malada and Kharos, Nargor, Calassa) and Ferumbras' Citadel.
- Pirates and Quara; outfit-addon quests; shop signs added to the map.

### Sources
- https://tibia.fandom.com/wiki/Updates/7.8
- https://www.tibiawiki.com.br/wiki/Updates/7.8
- tibia.com news 394 ("Changes in Gameplay After the Update"), 396 ("New Outfits"), 399 ("Major Game Update 7.8")
- https://tibia.fandom.com/wiki/Loot, https://tibia.fandom.com/wiki/Stamina

---

## 7.81 — August 29, 2006 — (patch)

### Engine / mechanics
- **Automatic character deletion changed.** Free-account characters are deleted after n months unused, where n is their level; the old exception for level 20 and above was removed. All characters on an account are deleted after 2 years without use. This is account/website policy.
- Recovery keys can now only be reissued through a paid letter from the Lost Account Interface (website/account only).

### Protocol / client
- Fixed the client showing the wrong number of premium days.

### Sources
- https://tibia.fandom.com/wiki/Updates/7.81
- tibia.com news 403 ("Various Announcements")

---

## 7.82 — October 13, 2006 — (Linux client release)

### Protocol / client
- First official Linux client release. Fandom lists no gameplay changes.

### Sources
- https://tibia.fandom.com/wiki/Updates/7.82
- tibia.com news 418 ("Linux Tibia Client Released")

---

## 7.9 — December 12, 2006 — Christmas Update 2006

### Engine / mechanics
- **Bank system.** Every character has a bank account at banker NPCs (deposit, withdraw, transfer). Rookgaard has a branch too. House rent and auction bids are now taken from the bank account. A bid locks the money for the highest bid plus the first rent. You must be logged out to bid. Sources: news 433 and 437.
- **Houses.** Permanent furniture except beds was removed; it is now bought and placed by the player. Windows got shutters that can be closed from inside.
- **Quest Log.** Shows quests that are started or completed.
- After death, a character gets an **empty bag** if its backpack slot was empty.
- **Slime** poison when drinking it was reduced, and slime can no longer kill you.
- **Rookgaard NPCs** were made beginner-friendly: you can no longer buy or sell by accident.
- Healer NPCs heal you even while busy talking to someone else.
- **Rookgaard trade channel.** Characters without a vocation only see the Rookgaard trade channel; characters with a vocation only see the regular one. Senior tutors and above can open both.
- Some raids now feature quests. The Christmas raid (Grynch Clan Goblins) was added.
- Rookgaard caves were changed so players cannot get stuck without a rope.
- Pair of Soft Boots became obtainable (the item existed since 7.1). Source: https://tibia.fandom.com/wiki/Pair_of_Soft_Boots.

### Protocol / client
- Quest log window. [inferred] Request quest log / quest line and the server replies.
- Writeable items show the date they were last written ([OTC] GameWritableDate at 790).
- "You are dead" dialog with an option to log in again with the same character.
- The Select Outfit dialog shows the outfit's name.
- Scroll arrows on chat tabs flash when a hidden tab gets new text.
- Eating and drinking show a sound text.

### Items
- Death Ring and Infernal Bolt (Fandom marks the Infernal Bolt as implemented in 7.9).
- Christmas decorations, presents and cards; Bookcase as movable furniture.

### Content (summary)
- Ab'Dendriel revamped (new tree-wall set).
- Pits of Inferno and its quest (below Plains of Havoc), and the Dream Realm / Dream Challenge.
- New creatures: Juggernaut, Undead Dragon, Hand of Cursed Fate, Lost Soul, Destroyer, Blightwalker, Hellhound, Nightmare, Spectre, Dark Torturer, Betrayed Wraith and others.
- New grass stubs and dungeon decoration all over the map.

### Sources
- https://tibia.fandom.com/wiki/Updates/7.9
- https://www.tibiawiki.com.br/wiki/Updates/7.9
- tibia.com news 433 ("Awesome New Game Features"), 437 ("Major Game Update 7.9")
- https://tibia.fandom.com/wiki/Bank, https://tibia.fandom.com/wiki/Advertising_Channel

---

## 7.92 — January 8, 2007 — 10th Anniversary Update

### Items
- Party items for Tibia's 10th anniversary, for example the Party Hat.

### Content (summary)
- Anniversary event creatures and raids. Fandom lists no engine changes. The website was also redesigned on the same day.

### Sources
- https://tibia.fandom.com/wiki/Updates/7.92
- https://www.tibiawiki.com.br/wiki/Updates/7.92
- tibia.com news 441

---

## 8.0 — June 26, 2007 — Summer Update 2007

### Engine / mechanics (vocation balancing: new damage formulas)
- **Melee and distance damage raised a lot.** Weapon damage now depends mainly on **skill**, magic damage mainly on **magic level**, and level gives only a small bonus every few levels. Druids and sorcerers up to about level 70–80 barely change, but high-level mage damage is lower. Rune damage by knights and paladins drops a lot. Healing runes and healing spells did **not** change. Source: news 528.
- **Level requirements on weapons and ammunition.** Below the required level you can still use the item, but at a damage penalty. The Fandom update page says damage is halved; news 536 says "your attack value will decrease".
- **Two-handed weapons are knight-only,** except staff-shaped clubs and polearm-shaped axes.
- **Some one-handed weapons have a defense modifier** (extra defense) that raises or lowers the shield's defense. Source: news 536.
- **You can no longer hold two shields at once.** Source: TibiaWiki BR 8.0.
- **Thrown weapons such as spears stay in your hand** instead of dropping to the floor. The Fandom Spear page says "spears no longer fall to the ground". News 536 says "ammunition that used to drop to the floor, now remains in the inventory".
- **Arrow and bolt damage depends on distance skill, including Burst Arrow,** which no longer depends on magic level.
- **Berserk (exori)** now costs a fixed amount of mana and scales with weapon and skill. Before, it cost level × 4 mana.
- **Find Person** now costs mana even when the target is offline.
- **Heal Friend** can no longer heal through walls. Source: Fandom Heal Friend page, "Summer Update 2007".
- **New knight and paladin "special attacks"** whose damage scales with weapon and skill (see the spells below).
- Rafts on the Ice Islands can no longer be blocked by luring creatures onto them (patch of Aug 9, 2007, still client 8.0).
- **Creature-head trophies** drop now and then for house decoration. **Ice fishing** and **dog sled** travel added. Ice Islands **potions that temporarily raise melee skill, distance skill or magic level** (news 531).
- Footprints appear in snow.

### Protocol / client
- A full new client download was required ("due to technical changes ... there will be no patch", news 536). OTClient has no separate gate for 8.0; it uses the same table as 7.8–7.92 up to 8.31.
- Windows Vista support. Community Managers get a red cape outfit.

### Spells & runes (new; Fandom `implemented = 8.0`)
| Spell | Words | Vocation | Notes (current wiki values) |
|---|---|---|---|
| Whirlwind Throw | exori hur | Knight | premium; level 28; 40 mana; hits target at range |
| Groundshaker | exori mas | Knight | premium; level 33; 200 mana; area |
| Fierce Berserk | exori gran | Knight | premium; level 90; 360 mana |
| Ethereal Spear | exori con | Paladin | level 23; 25 mana |
| Enchant Spear | exeta con | Paladin | premium; level 45; 350 mana; Spear → Enchanted Spear |
| Conjure Sniper Arrow | exevo con hur | Paladin | premium; level 24; 160 mana; 3 soul |
| Conjure Piercing Bolt | exevo con grav | Paladin | premium; level 33; 180 mana; 3 soul |
- Changed: Berserk (exori) now costs fixed mana and scales with weapon and skill.

### Items
- More than 60 new weapons.
- Ammunition: Sniper Arrow, Piercing Bolt, Onyx Arrow.
- Throwing weapons: Royal Spear, Enchanted Spear, Viper Star, Assassin Star.
- Bow: Elvish Bow.
- Fur Bag and Fur Backpack; Norseman outfit and its addons.
- Ice cream cones, tea and hot mead.

### Content (summary)
- Ice Islands (Hrodmir with the new hometown Svargrond, Grimlund, Helheim, Nibelor, Okolnir, Tyrsung) and the Svargrond Arena (10 bosses).
- Chakoyas, Barbarians, Frost Dragon, Ice Golem, Mammoth, Frost Giant(ess), Crystal Spider and others.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.00
- https://www.tibiawiki.com.br/wiki/Updates/8.0
- tibia.com news 528 ("Vocation Balancing"), 531 ("Cool New Things"), 536 ("Major Game Update 8.0"), 561 (Aug 9, 2007 patch)
- https://tibia.fandom.com/wiki/Spear, https://tibia.fandom.com/wiki/Berserk, https://tibia.fandom.com/wiki/Find_Person, https://tibia.fandom.com/wiki/Heal_Friend

---

## 8.1 — December 11, 2007 — Christmas Update 2007

### Engine / mechanics
- **New element system.** The elements are now physical, fire, energy, **earth** (poison is now earth and deals direct damage, not damage over time), **ice**, **holy** and **death**.
  - Creatures have per-element immunities, weaknesses and resistances.
  - Equipment and amulets can absorb a given element.
- **Vocation element roles:**
  - Sorcerers: fire and energy, plus the Sudden Death rune.
  - Druids: earth and ice. They can no longer make strong fire or energy runes but can still use them.
  - Paladins: holy.
  - Knights: physical, plus elemental damage from enchanted weapons. Knight attack spells take on the weapon's element.
- **Three new conditions:** Dazzled, Freezing and Cursed.
- **Healing and attack spells can now be used at the same time** (separate exhaust: "you will generally be able to use supportive spells like healing at the same time as attack spells", news 614 and 643).
- Healing runes and spells now need a good magic level to be effective.
- **Potions replace Lifefluid and Manafluid,** which are no longer sold in shops. There are 3 health potions (knight focus), 3 mana potions (mage focus), and paladins can use 2 of each. Potions have level and vocation restrictions (see Items).
- **Enchanting.** Premium druids and sorcerers charge gems at element shrines reached through occult teleporters in every city. Charged gems turn enchantable weapons into fire, ice, earth or energy weapons for a limited number of charges. Paladins can also enchant arrows and bolts.
- **Party shared experience.** The leader toggles it, and experience is split equally (rounded up). It is only active when:
  - the lowest level is at least 2/3 of the highest level;
  - every member is within 30 squares of the leader, allowing ±1 floor;
  - every member has attacked an aggressive monster or healed a member within the last 2 minutes.
  - Otherwise the party falls back to damage-based experience. Party shields flash, or show a red cross, when sharing is inactive.
  - Each member's share is cut by their own stamina. Soul points are only gained if the member's share is at least their level. Summons take their part before the split.
  - It does not apply to player kills on PvP-enforced worlds.
- **Swimming.** Public beach swimming areas exist. Entering the water removes all conditions. Invisibility, creature illusion, Chameleon, stealth rings and safe trade cannot be used in water.
- **Spear range reduced from 6 to 3 squares,** the same as all non-magical spears. Source: Fandom Spear page.
- **Strike spells, when you have a target, hit that target** (like Whirlwind Throw); with no target they work as before.
- **Bed Modification Kits** (green, red, yellow or blue bed); Trophy Stand.
- New festivities: New Year's Eve, Valentine's Day, Flower Month, Masquerade Days.

### Protocol / client
- Map cross turns black or white depending on the ground; new automap mark symbols (news 643).
- New condition icons for dazzled, freezing and cursed, sent in the u16 player-icons field. New element ids for damage and magic effects, and new missile and animation sprites.
- Party shields show shared-experience states (active, inactive, red cross, flashing). [inferred] new party-shield values in the creature packet.

### Spells & runes (new; Fandom `implemented = 8.1`)
| Spell | Words | Vocation | Notes (current wiki values) |
|---|---|---|---|
| Ice Strike | exori frigo | Sorcerer, Druid | level 8 |
| Terra Strike | exori tera | Sorcerer, Druid | level 13 |
| Death Strike | exori mort | Sorcerer | replaces Force Strike; druids lost it |
| Ice Wave | exevo frigo hur | Druid | |
| Terra Wave | exevo tera hur | Druid | |
| Eternal Winter | exevo gran mas frigo | Druid | premium; replaces Poison Storm (with Wrath of Nature) |
| Wrath of Nature | exevo gran mas tera | Druid | premium |
| Hell's Core | exevo gran mas flam | Sorcerer | premium; replaces Ultimate Explosion (with Rage of the Skies) |
| Rage of the Skies | exevo gran mas vis | Sorcerer | premium |
| Divine Missile | exori san | Paladin | premium; holy |
| Divine Caldera | exevo mas san | Paladin | premium; holy area |
| Divine Healing | exura san | Paladin | |
| Wound Cleansing | exura ico | Knight | premium then (made free in 8.7) |
| Icicle (rune) | adori frigo | Druid | premium; 5 charges |
| Avalanche (rune) | adori mas frigo | Druid | 4 charges |
| Stone Shower (rune) | adori mas tera | Druid | premium; 4 charges |
| Thunderstorm (rune) | adori mas vis | Sorcerer | premium; 4 charges |
| Stalagmite (rune) | adori tera | Druid, Sorcerer | replaces Envenom; 10 charges |

- **Changed rune words:**
  - Light Magic Missile → *adori min vis*
  - Heavy Magic Missile → *adori vis*
  - Great Fireball → *adori mas flam*
  - Sudden Death → *adori gran mort* (now death damage)
- **Fireball rune** became a single-target missile (like Heavy Magic Missile).
- **Great Fireball rune:** charges 2 → 4, mana 480 → 530 (Fandom Great Fireball page).
- **Removed:** Poison Storm, Force Strike (→ Death Strike), Envenom (→ Stalagmite), Ultimate Explosion (→ Hell's Core and Rage of the Skies).
- **Energy Wave** words changed from *exevo mort hur*; animations of the strikes and beams changed.
- **Heal Friend** mana 70 → 140 (Fandom Heal Friend page).

### Items
- Potions: Health, Strong Health, Great Health, Mana, Strong Mana, Great Mana.
- Wand of Plague → Wand of Decay (death).
- Quagmire Rod → Terra Rod; Tempest Rod → Hailstorm Rod; Volcanic Rod → Necrotic Rod (death). Moonlight Rod now does ice damage.
- Elemental arrows: Flaming, Shiver, Flash, Earth.
- Terra Amulet and elemental-protection equipment.
- New tools: Watering Can, Elvenhair Rope, Magical Inkwell. Throwing Cake.

### Content (summary)
- Tiquanda jungle expansion, Thais troll/rotworm/orc dungeons, Mount Sternum, Magician Tower, Mintwallin passage, Darashia/Ankrahmun nomad camps.
- New houses: Rosebud, Meriana Beach, Demon Tower, Nautic Observer.
- Secret Service and Travelling Trader quests. Jester, Brotherhood and Nightmare outfits.
- Cats, squirrels, dragon hatchlings, Cyclops Smith and Cyclops Drone, Troll Champion.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.10
- https://www.tibiawiki.com.br/wiki/Updates/8.1
- tibia.com news 614 ("Vocation Balancing Preview"), 633 ("Amazing New Features"), 643 ("Major Game Update 8.1")
- https://tibia.fandom.com/wiki/Potions, https://tibia.fandom.com/wiki/Lifefluid, https://tibia.fandom.com/wiki/Party, https://tibia.fandom.com/wiki/Spear
- Spell pages (Death Strike, Great Fireball, Heal Friend, Energy Wave)

---

## 8.11 — April 8, 2008 — (minor patch)

### Engine / mechanics
- **New name rules.** At most 3 words, and no special characters such as hyphens. They also apply to guild names, ranks and titles.
- **Health potion prices:** Health 45 gp (was 50), Strong Health 100 gp (was 110), Great Health 190 gp (was 250), with Great Health's average healing cut from 600 to 500.

### Items
- **Ultimate Health Potion:** knights level 130+, 310 gp, about 750 HP.
- **Great Spirit Potion:** paladins level 80+, 190 gp, about 300 HP and 150 mana.

### Content (summary)
- Creature rebalance:
  - Djinns give more exp and loot.
  - Vampire HP 475.
  - Warlock HP 3500.
  - Demons gain haste and paralyze.
  - Giant Spider gains a poison missile.
  - Hydra gains an ice strike; Frost Dragon's avalanche now paralyzes.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.11
- https://www.tibiawiki.com.br/wiki/Updates/8.11
- tibia.com news 716 ("Minor Patch Released - New Tibia Rules Valid Now!")

---

## 8.2 — July 2, 2008 — Summer Update 2008

### Engine / mechanics
- **NPC channel ("NPCs" chat).** NPC conversations run in a private NPC channel, so an NPC can talk to many players at once and can no longer be blocked. Selected NPC sentences are still shown in the default channel. Keywords are highlighted (in all Rookgaard NPCs and selected mainland NPCs). Source: news 748.
- **NPC trade window.** Saying "trade" opens a Buy/Sell list with item sprite, price, an amount slider, total and money in inventory. The trade fails with a warning if you lack money, room or capacity. Source: news 772.
- **Quests can give experience points.**
- **New-player flow:**
  - A Tutorial Island with a tutorial quest and illustrated tutorial hints.
  - At level 8 the Oracle sends you to the Island of Destiny to pick a vocation, with vocation cellars for characters below level 8.
  - Captain Kurt takes you to the mainland, where city guide NPCs mark places on your automap and escort characters below level 10 to the depot.
- **Kazordoon ore wagons:** a ticket costs 250 gp and lasts 1 week.
- Parcel costs 10 gp plus a separate label (11 gp in total) for players with the Postman quest.
- Cheese is now stackable.
- **Spellbooks that raise magic level and shield,** and armors restricted by vocation and level with skill or protection bonuses.
- Fansite items introduced.

### Protocol / client
- [inferred] NPC channel: open-private-NPC-channel packet and NPC say-to/from talk types. OTClient only adds NpcTo/NpcFrom message modes in its 840 table, because it does not implement 8.2/8.3 separately.
- [inferred] NPC trade window packets (open shop with item list, buy, sell, close, look at shop item, player money/goods update).
- [inferred] Server-sent tutorial hint and automap mark packets (city guides "mark places of interest on a character's automap").

### Spells & runes
- None in Fandom's spell data. Fandom's Wild Growth spell page says it became a rune "before the Summer Update 2008". This conflicts with the 8.4 sources; see Ambiguities.

### Items
- Bows: Composite Hornbow, Silkweaver, Warsinger, Yol's, Elethriel's.
- Crossbows: Modified Crossbow, Chain Bolter, The Ironworker, The Devileye, Royal Crossbow.
- Wands: Draconia, Starstorm, Voodoo. Rods: Northwind, Springsprout, Underworld.
- Glacier, Magma and Lightning amulets.
- Small Health Potion and Antidote Potion (sold by Lily in Rookgaard).
- New spellbooks; Lock Pick, Bait; new foods (cake, cookies, fruit and vegetables); Waterball; Demon Hunter outfit.

### Content (summary)
- Revamped Rookgaard, Darashia, Kazordoon, Femor Hills, Venore Amazon Camp, Plains of Havoc, Ghostlands, Green Claw Swamp and south of Thais. Banuta was made anti-surround.
- New hunting grounds: Behemoth cave, Bog Raider cave, Drefia Grim Reapers and Wyrms, Sea Serpent area, dwarf mines.
- The Ruthless Seven demon bosses. Orc War, Thieves Guild, Inquisition and Demon Oak quests.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.20
- https://www.tibiawiki.com.br/wiki/Updates/8.2
- tibia.com news 748 ("Improved NPC Chat System"), 772 ("Great New Features and Numerous New Items"), 785 ("Major Game Update 8.2")
- https://tibia.fandom.com/wiki/NPCs_Channel, https://tibia.fandom.com/wiki/Island_of_Destiny

---

## 8.21 — July 24, 2008 — (minor patches)

### Content (summary)
- Respawn and loot rebalance (Wyrm, Sea Serpent, elemental soils). Grim Reapers removed from the deeper Ankrahmun tombs. Quara Hydromancers no longer summon Water Elementals.
- NPC fixes. Anti-luring ramps at the Amazon camp bridge and in The Count's room.
- Fandom says the fixes came out over 3 days; client 8.21.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.21
- https://www.tibiawiki.com.br/wiki/Updates/8.21
- tibia.com news 799

---

## 8.22 — August 12, 2008 — (patch)

### Engine / mechanics
- **Spellwands** (fun item) can no longer be used on invisible characters.
- **Goblin Assassin and Goblin Scavenger** can no longer be summoned or convinced.

### Content (summary)
- Fewer Earth Elementals in Tiquanda; Wisps removed near Ab'Dendriel.
- NPC sales lists changed (goblets; Lily buys empty potion flasks). Iron Guildhall walls can be decorated.
- Minor client technical corrections.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.22
- https://www.tibiawiki.com.br/wiki/Updates/8.22
- tibia.com news 811

---

## 8.3 — September 30, 2008 — (patch)

### Engine / mechanics
- **Account names replace account numbers** for login, both on the website and in game ("you have to login with your account name and password from now on", news 844).
  - Account names are 6–30 characters, A–Z and 0–9, with at least one letter, and are not case-sensitive.
  - Old accounts could keep their number as their name, or rename once until Jan 31, 2009.
- **NPC trade improvements:**
  - "Buy with backpacks" (+20 gp per backpack).
  - Sort by price or name.
  - Item weight is shown.
  - Items you cannot afford are greyed out.
  - Items you carry are highlighted when selling.

### Protocol / client
- [inferred] The login packet carries an account **string**. OTClient gates GameAccountNames at **840** because it does not support 8.30 or 8.31; see Ambiguities.
- [inferred] The shop item list carries item weight.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.30
- https://www.tibiawiki.com.br/wiki/Updates/8.3
- tibia.com news 844 ("Patch and Website Update")

---

## 8.31 — October 1, 2008 — (patch)

### Protocol / client
- Bug fixes for NPC trade. No new features.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.31
- Fandom `Updates` timeline (cites news 847)

---

## 8.4 — December 10, 2008 — Christmas (Winter) Update 2008

### Engine / mechanics
- **Party channel.** Each party has its own chat channel, and loot messages are shown there to all members.
- **Shared experience bonus** when hunting as a party, only for creatures worth more than 20 experience.
- **Party buffs** (premium spells; free-account members still receive the buff). They affect an area around the caster, and the mana cost grows with the number of members.
- **New "strengthened" status** (green up-arrow icon) for any temporary skill boost, including rings.
- **Supportive spells, such as the party buffs, no longer delay melee, distance, wand or rod attacks.** Source: news 890.
- **Health potions no longer cure paralysis.** Source: news 890.
- **Heavy armors are restricted to knights and paladins:** Knight Legs and Knight Armor, Golden Armor, Dragon Scale Mail, Magic Plate Armor, Crown Armor.
- **Knight and paladin pairs of exclusive spells:**
  - Knights: Protector and Blood Rage. Paladins: Swift Foot and Sharpshooter.
  - Only one spell of each pair can be used; you switch between them at an NPC for a fee.
  - While active, Protector blocks attacking; Swift Foot blocks attacking; Sharpshooter slows you and cuts defense and healing.
- **Rookgaard and Island of Destiny banks are capped at 1,000 gold.** 1,000 gold is also the most money you can take to the mainland.
- You can no longer stay in Rookgaard's premium area after premium runs out.
- Rashid and other NPCs buy many more items.
- Shortcut to the Pits of Inferno for players who finished the quest.

### Protocol / client
- [inferred] Party channel: a party channel id plus loot messages.
- The "strengthened" icon is a new bit in the u16 player-icons field.
- OTClient has a separate 8.40 table: message modes renumbered (840), protocol checksum (adler32), account names, capacity as a u32, and 23 GM violation reasons; see the table at the top. **These OTClient 840 gates apply from 8.40.**

### Spells & runes (new; Fandom `implemented = 8.4`)
| Spell | Words | Vocation | Notes |
|---|---|---|---|
| Train Party | utito mas sio | Knight | premium; level 32; raises party weapon skills |
| Protect Party | utamo mas sio | Paladin | premium; level 32; raises shielding |
| Enchant Party | utori mas sio | Sorcerer | premium; level 32; raises magic level |
| Heal Party | utura mas sio | Druid | premium; level 32; small heal every 2 s for 2 min |
| Blood Rage | utito tempo | Knight | premium; raises melee skills, lowers defense |
| Protector | utamo tempo | Knight | premium; doubles shielding, cannot attack |
| Charge | utani tempo hur | Knight | premium; strong haste |
| Swift Foot | utamo tempo san | Paladin | premium; fast run, cannot attack |
| Sharpshooter | utori con | Paladin | premium; raises distance skill, slows, cuts defense |
| Holy Missile (rune) | adori san | Paladin | premium; paladin-only to make and use |
- **Wild Growth became a rune spell** (druid-only to make and use). Before, it was an instant spell ("exevo grav vita"). See Ambiguities.

### Items
- Holy Missile rune; Bronze, Silver and Gold Medals; Brocade Bag and Brocade Backpack; Yalaharian outfit.
- Many items got new sprites.

### Content (summary)
- The city of Yalahar (9 quarters), Mistrock, Fenrock, Vengoth (and the Beregar dwarf city per Fandom). New creatures and quests.
- Pits of Inferno creatures give much more experience. Creature loot and exp rebalanced.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.40
- https://www.tibiawiki.com.br/wiki/Updates/8.4
- tibia.com news 870 ("Second Update Teaser"), 890 ("Major Game Update 8.40")
- https://tibia.fandom.com/wiki/Party, https://tibia.fandom.com/wiki/Bank, https://tibia.fandom.com/wiki/Channels

---

## 8.41 — March 18, 2009 — Spring Patch 2009

### Engine / mechanics
- **Death penalty reduced.**
  - Up to level 24 you still lose 10% (without blessings or promotion).
  - From then on the loss falls slowly: level 50 loses about 1 level, then 0.5 level more per 50 levels (level 100 loses 1.5, level 150 loses 2, level 200 loses 2.5).
  - Skill loss uses the same percentage as experience loss.
  - Promotion still cuts the penalty by 30%.
- **Blessings:**
  - Price by level: levels 1–30 pay 2,000 gp; levels 31–119 pay 2,000 + 200 per level above 30; level 120+ pays 20,000 gp.
  - Each blessing cuts experience and skill loss by **8%** (was 10%).
  - Blessings now also cut item and container loss: 1/2/3/4/5 blessings give 30/55/75/90/100%.
  - Amulet of Loss is kept. The Phoenix Egg still gives a 10% discount on The Spark of the Phoenix. The Blessing of the Inquisition costs 10% more.
- **Stamina:**
  - Maximum cut from 56 h to **42 h**.
  - Regeneration: 1 min per 3 min offline, starting after 10 min offline; for hour 42, 1 min per 12 min offline.
  - **+50% experience in the first hour (hour 42) for premium players** (not for player kills on PvP-enforced worlds).
  - The last 14 h still give half experience.
- **2-second attack delay** after teleporting, changing floor, using a portal, NPC travel, Levitate or being kicked from a house. No attacks or aggressive spells during it, so stairhopping without being hit is no longer possible.
- **True invisibility.** Invisible creatures are no longer sent to the client, and missile runes cannot be aimed at an invisible creature's position.
- Double-experience week with the patch (event, not engine).

### Protocol / client
- **Experience counter** (client side): experience needed for the next level, exp/hour based on the last 15 minutes, time to the next level, and a reset option. It appears as a progress bar in the skill window.
- [inferred] Server-side: invisible monsters are not sent to the client at all.
- [OTC] At 841: login challenge (server sends a timestamp and random byte that the client echoes), message size check, and TileAddThing carries a stackpos byte.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.41
- https://www.tibiawiki.com.br/wiki/Updates/8.41
- tibia.com news 944 ("Death Penalty and Blessings"), 945 ("Stamina, Experience Counter and More"), 946 ("Spring Patch 2009")
- https://tibia.fandom.com/wiki/Stamina, https://tibia.fandom.com/wiki/Stairhopping

---

## 8.42 — April 22, 2009 — (patch)

### Protocol / client
- New privacy policy: the client sends OS type, language, RAM, CPU, GPU and video settings to the server.
- Bug fixes (for example crystal pedestal stacking).

### Sources
- https://tibia.fandom.com/wiki/Updates/8.42
- tibia.com news 971

---

## 8.5 — July 1, 2009 — Summer Update 2009

### Engine / mechanics
- **Black skull (Open/normal PvP).** It replaces banishment for excessive unjustified killing; the "player killing" rule was removed. A character gets it at **twice the red-skull frag limit**, for **45 days**. A black skull:
  - has every red-skull effect;
  - cannot target unmarked characters;
  - cannot use aggressive area spells or runes, untargeted waves, beams or strikes, burst arrows, summons, Undead Legion or Convince;
  - takes **100%** PvP damage instead of 50%;
  - respawns in the temple with at most 40 HP and 0 mana.
- **Kill credit.** The last 20 damage dealers within 60 seconds before a death count as killers.
- **Self-defense without a PZ lock** on normal PvP worlds (not PvP-enforced). Attacking a red or black skull gives a yellow skull.
- Attacking party members (green skull) does not cause a PZ lock (Fandom Skull System page).
- **New icons:** PZ block (two crossed red blades) and "in protection zone" (white dove).
- More protection zones: some shops, promotion places, royal rooms.
- **Server Log channel.** The default channel is split: system messages (last login, damage taken and dealt, loot in green, raid messages, broadcasts) go to Server Log. Typing in Server Log sends to Local Chat.
- **Marriage system:** Engraved Wedding Ring and Broken Wedding Ring, ceremonies in Thais, Ab'Dendriel and Kazordoon, divorce at Brewster or Lugri, honeymoon island Meluna.
- Spellbooks are lighter.
- **House yards and balconies are protected** from trash thrown from outside.
- **Elemental protection amulets with 5 charges** (Bonfire, Leviathan's, Sacred Tree, Shockwave).
- Hunting tasks (Grizzly Adams); Lokur becomes a banker; Lucius / Lightbearer event, cooking event (Jean Pierre).
- Bosses (Horned Fox, Demodras, Necropharus, Tiquanda's Revenge) no longer have a fixed spawn place.

### Protocol / client
- Server Log channel (a new fixed channel id). New skull value **black**. New icon bits for the PZ block and the PZ.
- [OTC] At 850: the GM-actions (rule violation) packet sends 20 reasons.

### Items
- Crown, Demon and Moon backpacks; Orange Bag and Orange Backpack.
- Wedding rings; Musician's Bow; Claw of 'The Noxious Spawn'.
- Secret Service tools (Golem Disassembler, Mechanical Fishing Rod and others).
- Giant Spider Silk renamed to Spider Silk.

### Content (summary)
- Carlin (with Northport and Senja), Thais (with Greenshore and Fibula) and Edron revamped. Isle of Evil; Medusa.
- New hunting grounds near Beregar, in Vandura Mountain, the Tiquanda water elemental cave and the Darashia dragon lair. Pilgrimage of Ashes; Shadows of Yalahar quest.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.50
- https://www.tibiawiki.com.br/wiki/Updates/8.5
- tibia.com news 996 ("Expansion of the Skull System"), 1017 ("Further Changes..."), 1021 ("Major Game Update 8.50")
- https://tibia.fandom.com/wiki/Skull_System, https://tibia.fandom.com/wiki/Channels

---

## 8.51 — October 1, 2009 — (patch)

### Protocol / client
- Copying a link out of the client now shows a warning about the risks of external links. This caused client crashes, which 8.52 fixed.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.51
- Fandom `Updates` timeline. The official news (ids 1091 and 1092) could not be retrieved; the archived pages were empty.

---

## 8.52 — October 1, 2009 — (patch)

### Protocol / client
- Fixes kicks and graphical cloning caused by 8.51.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.52

---

## 8.53 — November 5, 2009 — Autumn Patch 2009

### Engine / mechanics
- **World types renamed and realigned:**
  - Non-PvP → **Optional PvP**
  - PvP → **Open PvP**
  - PvP-enforced → **Hardcore PvP**
- **War system (all world types).**
  - A guild leader declares war on the website. A guild can be in at most 5 wars.
  - Terms: 7–180 days, frag limit up to 1,000, penalty up to 2 billion gp, plus a 1,000 gp fee held in escrow.
  - Killing a war opponent is always justified, but attacking one gives a PZ lock, and hitting back does too.
  - War icons (red, green, blue) on characters. Kills and war results are announced in the guild channel.
- **Optional PvP:**
  - **No blocking.** Moving twice into an occupied square within 1 s lets you walk through characters and their summons, making a stack. This is off on special squares (depot fronts, quest/level doors). War opponents still block each other.
  - In the first 60 s after taking PvP damage, war participants and their summons cannot be healed or buffed by players outside the war.
  - Paralyzing is only possible against war opponents.
  - A war participant's Magic Wall and Wild Growth only affect their opponents. Allies and uninvolved players pass through; a Magic Wall collapses when an ally walks across.
  - Weapon and shielding skills do not advance in war PvP.
- **Stacking rules on all world types:**
  - The first character on a square stays on top of the stack.
  - Clicked attacks hit only the top character; area attacks hit the whole stack.
  - Characters at stack position 2 or lower cannot attack, cast area spells or runes, loot or heal others ("It is too crowded here! You have to move first.").
- **Open PvP:** paralyzing a player now counts toward skull rules.
- **Hardcore PvP:** blessings and the Amulet of Loss become available, and players no longer gain experience from player kills.
- **Character World Transfer.** The island of Travora has a special depot. A character can transfer once per 6 months, with no red or black skull, no house, guild or marriage, and at most 1,000 items (most equipment limited to 1 each). Transfers go only to the same or a more restricted PvP type. Not from Rookgaard. Price per news 1112: EUR 19.95 (the Fandom 8.53 page says EUR 19.15; this looks like a typo).
- **Rookgaard can only be left at level 8 or 9.**
- **Snap-backs.** Bumping into a character or creature produces a "snap-back" (like a refused house door) on all worlds, because of the Optional PvP no-blocking. Changed again in 8.54.
- Changing a character's sex moved to the character page (website).

### Protocol / client
- War emblems on creatures (Fandom: "Icons for people involved in a war (red, green, blue)"). OTClient gates the emblem byte at **854**; see Ambiguities.
- [inferred] Snap-back (cancel walk) is sent when a move is refused because of stacking.

### Items
- Friendship Amulet (fansite item).

### Content (summary)
- Travora. Wider Tiquanda rope bridge with a ramp instead of a ladder (anti-luring). Park Lane 3a/3b changed.
- Fandom notes that the test-server client before this patch was numbered 8.56.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.53
- https://www.tibiawiki.com.br/wiki/Updates/8.53
- tibia.com news 1107 ("World Type Realignment and War System"), 1112 ("Character World Transfer and Further Changes"), 1117 ("Autumn Patch 2009")
- https://tibia.fandom.com/wiki/Character_World_Transfer, https://tibia.fandom.com/wiki/Hardcore_PvP

---

## 8.54 — December 9, 2009 — Christmas Update 2009

### Engine / mechanics
- **Snap-back change.** Snap-backs now only happen when stacking into the other creature, character or object is actually possible. So:
  - none on Open or Hardcore PvP;
  - on Optional PvP, only with characters not at war with you, their summons, and their Magic Walls or Wild Growths.
- **Creature products.** Many monsters drop new light, stackable loot items instead of some heavy items, and some monsters drop different food (for example Bandit drops Tomato, Hydra drops Cucumber).
- **Houses next to water** got their water-border tiles back (items can be placed on them again).
- The Help channel's welcome message changed (Fandom Help Channel page).

### Protocol / client
- [OTC] At 854: creature emblem byte (guild-war emblems) when a creature is first sent, and an "unpass" byte in the known-creature packet.

### Items
- Zaoan set, Guardian Boots, Spellweaver's Robe, Sai.
- Dragon, Minotaur, Santa, Heart and Expedition backpacks.
- Beetle Necklace, Wailing Widow's Necklace, Lucky Clover Amulet. Many creature products.

### Content (summary)
- The continent of Zao: the dwarf base Farmine (no houses), Chazorai, Dragonblaze Peaks, Muggy Plains, Zao Steppe, Zzaion.
- High Class Lizards and Draken; Warmaster outfit; Isle of Strife tournament. Lucius' reward room for the Lightbearer event.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.54
- https://www.tibiawiki.com.br/wiki/Updates/8.54
- tibia.com news 1158 ("A Precious Parcel"), 1168 ("Major Game Update 8.54")

---

## 8.55 — March 17, 2010 — Spring Patch 2010

### Engine / mechanics
- **Stamina:**
  - **No loot below 15 h.** If the highest damage dealer has 14 h or less of stamina, the monster's loot is destroyed.
  - **Happy hours doubled:** premium players get +50% experience for the first 2 hours (down to hour 40).
  - Happy-hour regeneration: 1 min per **10** min offline (was 12).
- **Name reports.** Every player can report character names through a new in-game dialog. Limits: at most 2 pending reports, and at most 4 pending plus rejected in 30 days.
- **Faster kicks after a ban.** Banished characters are kicked within a narrow time frame (better bot detection).
- Namelocked characters get 3 rename tries, then a generated name.
- Pits of Inferno shortcuts.
- Fix for "already logged in" after logout errors. Banishments are no longer shown on character pages (website).

### Protocol / client
- [inferred] New in-game report dialog (name report) packet.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.55
- https://www.tibiawiki.com.br/wiki/Updates/8.55
- tibia.com news 1257 ("Spring Is in the Air!"), 1263 ("Spring Patch 2010")

---

## 8.56 — May 5, 2010 — (client patch)

### Engine / mechanics
- **Statement reports** (illegal public statements) and **bot reports** are now possible in game.

### Protocol / client
- [inferred] The report dialog is extended with statement and bot report types.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.56
- tibia.com news 1318 ("Client Patch 8.56")

---

## 8.57 — May 6, 2010 — (client patch)

### Engine / mechanics
- NPCs and creatures can no longer be reported for in-game offences. Minor bug fixes.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.57
- tibia.com news 1324 ("Client Patch 8.57")

---

## 8.6 — June 30, 2010 — Summer Update 2010

### Engine / mechanics
- **Runes and potions are stackable.**
  - A newly made rune keeps its usual count (1, 2, 3, 4, 5, 6 or 10).
  - A full old-style rune weighs about 2.1 oz in total, so each rune weighs 2.1 / (charges of a full rune).
  - Each potion weighs 0.9 oz more (18/20, to account for the backpacks no longer needed).
  - Runes with more charges than normal became "glowing keepsake" decorations.
- **Items stack automatically into existing stacks:** potions, runes, food and money from NPCs, skinned creature products.
- **Loot no longer comes in bags.** All loot is visible directly when you open the corpse.
- **Key Ring removed.** Each became a Jewelled Backpack (22 slots, 17 oz) containing a Broken Key Ring.
- **Achievements.** More than 80 at launch, some secret. They are account-wide but points are per character, up to 10 points each, and you can show 5 on the character page. There is a highscore list.
- **Unified spell text.** Only the canonical spell words are shown on screen and in the default channel (for example "Ex Ura" or "exura \"im the best sorcerer" shows as `exura`).
- **Field runes** on Optional PvP now last as long as on Open PvP.
- **Statement reports** extended to party, guild, private-chat, default and private-message channels.
- **"Kick" feature** for the main captains, to stop players blocking or trapping boats.
- **Bank NPC** only pays out withdrawn money if you have the money and enough capacity (TibiaWiki BR).
- Dead Fire Elementals leave "remains of an elemental" instead of a fire field. Dead slimes leave a pool of slime (TibiaWiki BR).
- High Class Lizards can be skinned with the Obsidian Knife for Lizard Leather.
- Crystalline Armor and Swamplair Armor can be sold to Rashid.

### Protocol / client
- [OTC] At 860: attack and follow packets carry a u32 sequence number (GameAttackSeq).
- Stackable runes: the rune count is now the stack count. [inferred] The item data marks runes and potions as stackable and the client sends counts for them.

### Items
- Jewelled Backpack, Heavy Crate, Loot Bag (item). Gold and Silver rune emblems.
- Many new loot items; many item sprites changed. Wayfarer outfit.

### Content (summary)
- Northern Zao (Razachai, the lizard capital), a forbidden village, a new dungeon under Banuta, the "ancient evil" storyline.

### Sources
- https://tibia.fandom.com/wiki/Updates/8.60
- https://www.tibiawiki.com.br/wiki/Updates/8.6
- tibia.com news 1356 ("Loot, Runes and Potions"), 1371 ("Achievements and Further New Stuff"), 1387 ("Major Game Update 8.6")
- https://tibia.fandom.com/wiki/Key_Ring

---

## Ambiguities

1. **Wild Growth becomes a rune: 8.4 or 8.2?** The Fandom Wild Growth spell page says it became a rune "before the Summer Update 2008" (8.2). The Fandom 8.40 update page, TibiaWiki BR 8.4, and official news 870 (8.4 teaser) and 890 all place it in **8.4**. Treat 8.4 as correct.
2. **Two-hour stamina happy hour: 8.54 or 8.55?** The Fandom Stamina page says the Christmas Update 2009 (8.54). The Fandom and BR 8.55 pages and official news 1257 and 1263 say the **Spring Patch 2010 (8.55)**. Treat 8.55 as correct.
3. **Account names in the login protocol: 8.30 or 8.40?** Official news 844 and the wiki say login by account name started with 8.30 (Sep 30, 2008). OTClient gates `GameAccountNames` at **840**, but OTClient does not implement 8.30 or 8.31 separately. The website feature is 8.30; the exact client version that sends a string account is unconfirmed (probably 8.30).
4. **War emblems: 8.53 or 8.54?** The Fandom 8.53 page lists "Icons for people involved in a war (red, green, blue)" in 8.53 (Nov 5, 2009). OTClient reads the emblem byte from **854**. Either the byte came in 8.53 and OTClient folds 8.53 into its earlier handling, or 8.53 sent it differently. Check against an 8.53 capture if you ever support 8.53.
5. **Protocol checksum, login challenge and other protocol gates (840, 841, 854, 860)** come only from OTClient. TibiaWiki does not document protocol. The 840 and 841 gates fall in 8.40 (Dec 10, 2008) and 8.41 (Mar 18, 2009).
6. **8.0 weapon level penalty.** The Fandom 8.00 page says damage is "reduced by half". Official news 536 and 528 only say the attack value "will decrease" or there is "a drawback in your damage output". Neither gives a formula.
7. **Equipment that raises magic level.** The Fandom Magic Level page says "since the Winter Update 2008" but links to 8.2, which is the *Summer* Update 2008. Official news 772 (8.2) confirms spellbooks that raise magic level arrived in **8.2**.
8. **8.11 announcement id.** The Fandom 8.11 page cites news 716; the Fandom `Updates` timeline cites 719. News 716 holds the 8.11 announcement (verified).
9. **8.51 and 8.52** both have the date October 1, 2009 on Fandom. The official news (1091, 1092) could not be retrieved; the Wayback copies were empty. Neither is confirmed by an official source.
10. **8.53 client number.** Fandom notes the test-server client before the Autumn Patch 2009 was numbered **8.56**, while the live patch was **8.53**. The 8.56 released on May 5, 2010 is a different client.
11. **Potions: 8.0 or 8.1?** The Fandom Potions page and every potion item page say `implemented = 8.10`, and official news 614 and 643 confirm potions arrived in 8.1. The 8.0 "potions" in news 531 are Ice Islands quest flasks that temporarily raise skills, not health or mana potions. The TibiaWiki BR 8.0 page has an empty "Poções" item-list heading that lists nothing.
12. **Thrown spears no longer dropping (8.0) vs. spears breaking.** The 8.0 sources say thrown spears and ammunition "no longer fall to the floor". TibiaWiki BR's Spear page gives a 3.7% break chance today and says spears "once did not break", without saying when breaking was added.
13. **Character World Transfer price.** The Fandom 8.53 page says EUR 19.15; official news 1112 says EUR 19.95. This is a website/payment detail, not engine.
14. **Version naming.** Fandom uses 2-digit page names (`Updates/8.00`, `8.10`, `8.20`, `8.30`, `8.40`, `8.50`, `8.60`). Official news and TibiaWiki BR use 8.0, 8.1, 8.2 and so on. They are the same releases. Protocol code usually uses 800, 810, 820, 830, 840, 850, 860.
