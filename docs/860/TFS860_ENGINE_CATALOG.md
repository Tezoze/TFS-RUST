# 8.60 systems in the reference source

What `reference/860src` (the TFS 1.8 downgrade) has for each system that existed in
Tibia 8.60, with file references. Paths are relative to `reference/860src`.

Only 8.60 systems are listed. The source also carries later Tibia features and
OT-only systems; none of those are part of the shard and they are left out here.

The source often runs an 8.60 system with modern numbers. Where it does, the entry
gives the **8.60 value** (from [the wiki file](TIBIAWIKI_UPDATES_780_860.md)) and marks
the source value as *not 8.60*. Port the 8.60 value. Version gates are in the
[feature timeline](README.md).

## Character progression

- **Experience curve.** `exp(L) = ((L-6)*L + 17)*L - 12) / 6 * 100`, the Cipsoft curve.
  Level-ups add the vocation's hp, mana and cap per level; losing a level removes them.
  `src/player.h:268`, `src/player.cpp:4404-4420`.
- **Skill advancement.** Tries for the next level = `skillBase[skill] * mult^(level-11)`,
  skillBase fist 50, club 50, sword 50, axe 50, distance 30, shielding 100, fishing 20.
  Multipliers per vocation in `data/XML/vocations.xml`. `src/vocation.cpp:184-222`.
- **Magic level.** Mana for the next level = `1600 * manamultiplier^(ml-1)`. Multipliers:
  sorcerer and druid 1.1, paladin 1.4, knight 3.0, none 4.0. `src/vocation.cpp:224-259`.
- **Vocations and promotion.** Four vocations, four promotions (ids 1-8) and None (0).
  Promotion needs a premium account; a free account is demoted on login and promoted
  again when premium returns. In 8.60 an NPC sells promotion (level 20, 20,000 gp).
  `src/player.cpp:6965`, `data/scripts/creaturescripts/others/player_login_logout.lua:25-34`.
- **Premium account.** Gates promotion, premium spells and outfits, beds, private chat
  channels and premium areas. `data/lib/core/player.lua:183-186`.
- **Soul points.** Max 100 for vocations, 200 for promotions. Regen 1 point per 120 s
  (vocations) or 15 s (promotions) while the soul condition runs. The condition (4 min)
  starts when a kill gives experience of at least the player's level. Conjuring costs
  soul. `data/XML/vocations.xml`, `default_onGainExperience.lua:1-3,38-43`.
- **Capacity.** Per level: knight 25, paladin 20, sorcerer and druid 10. New characters
  start with 470.

## Regeneration and food

- **Food regeneration.** While fed, hp and mana tick at the vocation's rate:
  sorcerer and druid hp 5 per 6 s, mana 5 per 3 s; paladin 5 per 4 s both; knight hp 5
  per 3 s, mana 5 per 6 s. Promotions: master sorcerer and elder druid hp per 4 s,
  mana per 2 s; royal paladin 3 s / 3 s; elite knight 2 s / 4 s. Food adds
  `foodValue * 12` seconds, up to 1200 s ("You are full."). No regeneration in a
  protection zone. `src/condition.cpp:1099-1180`, `src/player.cpp:8761-8774`,
  `data/scripts/actions/others/food.lua:95-110`.
- **Beds.** Premium only, on a house tile. The player logs out asleep. On waking: +1 hp
  and +1 mana per 30 s slept, limited by food left, and +1 soul per 15 min.
  `src/bed.cpp:20-22,104-131,323-362`.

## Stamina

8.60 values (7.8, changed in 8.41 and 8.55):

- Pool 42 h (2520 min). Hunting spends 1 minute per minute.
- Premium players get +50% experience in the first 2 h (above 40 h).
- Half experience at 14 h (840 min) or less; no experience at 0.
- No loot when the top damage dealer has 14 h or less.
- Offline regeneration starts after 10 min logged out: 1 min per 3 min offline up to
  40 h, then 1 min per 10 min up to 42 h.

The source matches these, except for regeneration inside a protection zone and on
trainers, which are *not 8.60*.
`data/lib/core/player.lua:530-569`, `data/scripts/creaturescripts/others/regeneratestamina.lua`,
`src/player.cpp:2996-3100`, `data/scripts/eventcallbacks/monster/default_onDropLoot.lua:108-113,190`.

## Death

- **Experience, skill and magic-level loss (8.41 curve).** Level 25 and up:
  `loss% = (L+50) * 50 * (L² - 5L + 8) / totalExp` with `L = level + levelPercent/100`.
  Below 25: 10%. Multiply by `1 - (30 * promoted + 8 * blessings) / 100`. Skills and
  magic level lose the same percentage. `src/player.cpp:4372-4430, 6970-7003`.
- **Blessings.** 8.60 has five: Spiritual Shielding, Embrace of Tibia, Fire of the Suns,
  Spark of the Phoenix, Wisdom of Solitude. Each cuts the loss by 8%. Price: 2,000 gp up
  to level 30, then +200 per level, 20,000 gp from level 120. Twist of Fate arrived in
  8.62 and is not part of 8.60. The source's 8-slot layout, with Twist of Fate in
  slot 1, is *not 8.60*. `src/player.cpp:4435-4448, 7005`.
- **Item loss.** Each equipped item drops with a chance by blessing count; 1-5
  blessings give 30/55/75/90/100% protection. Containers drop at a matching higher
  rate. Red or black skull drops everything. An Amulet of Loss stops the drop (not for
  red or black skull) and is used up. `data/scripts/creaturescripts/others/droploot.lua`.
- **Black skull respawn.** 40 hp and 0 mana. `src/player.cpp:4450-4456`.
- **Death list.** Keeps the killer and the top damage dealer, each with an unjustified
  flag. `data/scripts/creaturescripts/others/playerdeath.lua`.
- **Corpse ownership.** 10 s for the top damage dealer or their party.
  `src/actions.cpp:289-308`, `src/player.cpp:2190`.

## PvP and skulls

- **World types.** Optional PvP, Open PvP and Hardcore PvP (renamed in 8.53).
  `src/combat.cpp:629-645`, `src/player.cpp:6236,6877`.
- **Protection level.** Players under it cannot attack or be attacked.
  `src/combat.cpp:531-546`.
- **Secure mode.** Blocks attacks on unmarked players. `src/combat.cpp:479-482`.
- **Skulls.** Yellow (shown to the victim when attacked back), green (party), white
  (attacked an unmarked player), red (too many unjustified kills), black (8.5: twice
  the red limit, 45 days). 8.60 counts frags over day, week and month windows; the
  source's single draining counter is *not 8.60*. `src/player.cpp:6243-6265,6334-6370,6877-6950`.
- **Black skull limits.** Cannot attack unmarked characters, cannot use area attacks or
  summons, takes full PvP damage. `src/combat.cpp:542`, `src/game.cpp:7994-7998`.
- **PvP damage.** Halved between players, except against a black skull.
  `src/combat.cpp:1286-1290,1696-1704`.
- **PZ lock.** 60 s after an aggressive action against a player. Blocks entering a
  protection zone and logging out. `src/player.cpp:4620-4635,6230-6266`.
- **Zones.** Protection zone, no-PvP zone, PvP (arena) zone with no loss, no-logout
  tiles. `src/player.cpp:6343-6345`.
- **Guild wars (8.53).** War kills are justified, are announced, and use a frag limit.
  The emblem byte is in the creature packet (see [WIRE_860.md](WIRE_860.md)). In 8.60 a
  war is declared on the website; the source declares it in game.
  `src/guild.cpp:600-720`, `src/player.cpp:6353-6366,7261-7290`.
- **Rule violation report (Ctrl+J).** Parsed and stored. `src/protocolgame.cpp:3176-3200`.
  The 8.60 Rule Violations channel (Ctrl+R) is not in the source.
- **Bug report.** `0xE6`. `src/protocolgame.cpp:3210`.

## Combat

- **Player weapon damage.** Source: `max = round(level/5 + ((skill/4 + 1) * (attack/3) * 1.03) / attackFactor)`.
  `src/weapons.cpp:177-181`. TFS-RUST keeps its own 8.0 tuning (`attack_tuning`).
- **Fight modes.** attackFactor offensive 1.0, balanced 1.2, defensive 2.0.
  `src/player.cpp:1799-1825`.
- **Defense and armor.** Defense = `(defSkill/4 + 2.23) * defValue * 0.15 * defenseFactor`,
  using the shield (or weapon plus extra defense). Block takes off `rand(def/2, def)`.
  Armor above 3 takes off `rand(armor/2, armor - (armor%2 + 1))`.
  `src/player.cpp:1395-1407,1767-1797`, `src/creature.cpp:1011-1070`.
- **Monster melee.** `max = ceil(skill * attack * 0.05 + attack * 0.5)`. `src/weapons.cpp:171-174`.
- **Distance hit chance.** By distance and skill; spears and throwing weapons cap at 75%,
  bows and crossbows at 90%. A miss lands on a nearby tile. `src/weapons.cpp:865-990`.
- **Ammo and throwing weapons break** by `breakChance`. `src/weapons.cpp:631`.
- **Wands and rods.** Level, mana per shot, damage range and element, from `items.xml`.
- **Elements (8.1).** Physical, energy, earth, fire, ice, holy, death, life drain,
  mana drain, drown. Items absorb by element. `src/enums.h:341-357`.
- **Spell formulas.** 8.60 spells use `(level * 2 + magicLevel * 3) * x + y`, which is the
  source's default `LEVELMAGIC` formula (`src/combat.cpp:301-330`). Every spell script
  in the source overrides it with the later `level/5 + ml * x` formulas, which are
  *not 8.60*.
- **Magic shield.** Damage comes off mana first. `src/game.cpp:8162-8200`.
- **Conditions.** Poison, fire, energy, drown, haste, paralyze, outfit, invisible,
  light, magic shield, in-fight, drunk, regeneration, soul, muted, freezing, dazzled,
  cursed (8.1), strengthened (8.4). `src/enums.h:520-558`.
- **Exhaustion.** Actions 200 ms, ex-actions 1000 ms, potions (source 1500 ms; check the 8.60 value), healing and attack
  spells on separate exhaust (8.1). 8.60 has no cooldown bar. `src/spells.cpp:873-890`.
- **Attack speed.** 2000 ms for every vocation. The source's 250 ms is *not 8.60*.
- **Summons.** Summon and convince. `src/creature.cpp:1411`.

## Party

- **Party.** Invite, join, revoke, pass leadership, leave, share experience. Party shields,
  green skull among members, party channel (8.4). `src/party.cpp`, `src/protocolgame.cpp`.
- **Shared experience (8.1, bonus 8.4).** Active when the lowest level is at least 2/3 of
  the highest, everyone is within 30 squares and ±1 floor of the leader, and everyone
  attacked a monster or healed a member in the last 2 minutes. 8.60 splits evenly
  (rounded up) with a small bonus for creatures over 20 experience. The source's bonus
  by vocation count (1.2 / 1.35 / 1.7 / 2.0) is *not 8.60*. `src/party.cpp:563-660`.

## Movement and world

- **Speed.** `220 + 2 * (level - 1)`, step time `1000 * groundSpeed / speed`, diagonal
  steps cost 3×. `src/player.cpp:6064-6072`, `src/creature.cpp:1741-1775`.
- **World light.** One real hour is one game day. `src/game.cpp:9116-9143`.
- **Idle kick.** Warning after 15 min idle, kick a minute later. `src/player.cpp:3638-3654`.
- **Raids.** Announce, single spawn and area spawn steps. `src/raids.cpp`.
- **Server save.** Warning, then save.

## Communication

- **Chat.** Say, whisper, yell (uppercase, 30 s exhaust), private messages, NPC talk,
  guild channel, party channel, private chat channels (premium, invite and exclude),
  red and orange channel talk. Spam mute. `src/game.cpp:6870-6902`, `src/chat.cpp`,
  `src/player.cpp:3632-3636`.
- **VIP list.** Add and remove, with online and offline notices. 20 entries free,
  100 premium.
- **Text windows.** Books, letters and the house access list (`0x89`, `0x8A`).

## Items and containers

- **Depot.** One locker per town holding a depot chest. 2000 items free, 10000 premium.
  `src/player.cpp:2519-2567`.
- **Mailbox, parcels, letters.** `src/mailbox.cpp:91-140`.
- **Player trade.** `0x7D`, `0x7E`, `0x7F`, `0x80`.
- **NPC trade window (8.2).** `0x79`-`0x7C`. Bank NPCs.
- **Runes (8.6 stackable) and potions (8.1, stackable in 8.6).** Potions have level and
  vocation limits and give back empty flasks. `data/scripts/actions/others/potions.lua`.
- **Decay, charges, duration, fields, magic wall, wild growth.** `src/decay.cpp`.
- **Use and rotate.** `0x82`-`0x85`. Rope, shovel, pick, machete, scythe, fishing,
  skinning (`data/scripts/actions/tools/*`).
- **Hotkey use on self or target.**
- **Food, fluids, instruments, doors (level, quest, house), keys, ladders, holes, traps,
  snow footprints.** `data/scripts/actions/others/*`, `data/scripts/movements`.

## Houses

- **Houses and guildhalls.** Owner, subowner and guest lists, door lists, beds, kick,
  house spells (`aleta som`, `aleta grav`, `aleta sio`, `alana sio`). Rent is paid from
  the bank; unpaid rent sends warnings and then the house is lost. 8.60 sells houses by
  website auction. `src/house.cpp:669-760,1755-1876`, `data/scripts/spells/house`.

## Guilds

- **Guilds.** Ranks (leader, vice-leader, member), guild channel, guild nick. 8.60
  manages guilds on the website. `src/guild.cpp`.

## Outfits, quest log, interface

- **Outfits and addons.** Outfit window `0xD2` / `0xD3`, addons 1 and 2. See the table below.
- **Quest log (7.9).** `0xF0` / `0xF1`. `data/scripts/network/quests/quests.lua`.
- **Look.** `0x8C`, `0x8D`.
- **Spellbook.** `data/scripts/actions/others/spellbook.lua`. Instant spells are learned
  from NPCs.
- **Character list.** World IPv4 and port. `src/protocollogin.cpp`.
- **Monsters.** Flags, summons, elements, loot, spells, corpses. Despawn range 2,
  radius 50.

## Data tables

### Vocations

From `data/XML/vocations.xml`, 8.60 columns only.

| id | client | name | from | cap/lvl | hp/lvl | mana/lvl | hp ticks/amount | mana ticks/amount | mana mult | soul max | soul ticks |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | 0 | None | 0 | 10 | 5 | 5 | 6/1 | 6/1 | 4.0 | 100 | 120 |
| 1 | 3 | Sorcerer | 1 | 10 | 5 | 30 | 6/5 | 3/5 | 1.1 | 100 | 120 |
| 2 | 4 | Druid | 2 | 10 | 5 | 30 | 6/5 | 3/5 | 1.1 | 100 | 120 |
| 3 | 2 | Paladin | 3 | 20 | 10 | 15 | 4/5 | 4/5 | 1.4 | 100 | 120 |
| 4 | 1 | Knight | 4 | 25 | 15 | 5 | 3/5 | 6/5 | 3.0 | 100 | 120 |
| 5 | 3 | Master Sorcerer | 1 | 10 | 5 | 30 | 4/10 | 2/10 | 1.1 | 200 | 15 |
| 6 | 4 | Elder Druid | 2 | 10 | 5 | 30 | 4/10 | 2/10 | 1.1 | 200 | 15 |
| 7 | 2 | Royal Paladin | 3 | 20 | 10 | 15 | 3/10 | 3/10 | 1.4 | 200 | 15 |
| 8 | 1 | Elite Knight | 4 | 25 | 15 | 5 | 2/10 | 4/10 | 3.0 | 200 | 15 |

Skill multipliers (fist, club, sword, axe, distance, shielding, fishing):
sorcerer and master sorcerer 1.5, 2.0, 2.0, 2.0, 2.0, 1.5, 1.1; druid and elder druid
1.5, 1.8, 1.8, 1.8, 1.8, 1.5, 1.1; paladin and royal paladin 1.2, 1.2, 1.2, 1.2, 1.1, 1.1, 1.1;
knight and elite knight 1.1, 1.1, 1.1, 1.1, 1.4, 1.1, 1.1. Attack speed 2000 ms for all.

### Spells

The source's spell scripts use later levels, mana costs, cooldowns and formulas, so
they are not a reference for 8.60. Take the spell list from
[TIBIAWIKI_UPDATES_780_860.md](TIBIAWIKI_UPDATES_780_860.md) (new spells per update) on
top of the 7.72 and 8.0 spells TFS-RUST already has.

### Outfits

8.60 outfits from `data/XML/outfits.xml`. Looktypes are female / male.

| Outfit | Female | Male | Premium | Unlocked by default |
|---|---|---|---|---|
| Citizen | 136 | 128 | no | yes |
| Hunter | 137 | 129 | no | yes |
| Mage | 138 | 130 | no | yes |
| Knight | 139 | 131 | no | yes |
| Noblewoman / Nobleman | 140 | 132 | yes | yes |
| Summoner | 141 | 133 | yes | yes |
| Warrior | 142 | 134 | yes | yes |
| Barbarian | 147 | 143 | yes | yes |
| Druid | 148 | 144 | yes | yes |
| Wizard | 149 | 145 | yes | yes |
| Oriental | 150 | 146 | yes | yes |
| Pirate | 155 | 151 | yes | no |
| Assassin | 156 | 152 | yes | no |
| Beggar | 157 | 153 | yes | no |
| Shaman | 158 | 154 | yes | no |
| Norsewoman / Norseman | 252 | 251 | yes | no |
| Nightmare | 269 | 268 | yes | no |
| Jester | 270 | 273 | yes | no |
| Brotherhood | 279 | 278 | yes | no |
| Demon Hunter | 288 | 289 | yes | no |
| Yalaharian | 324 | 325 | yes | no |
| Newly Wed | 329 | 328 | no | no |
| Warmaster | 336 | 335 | yes | no |
| Wayfarer | 366 | 367 | yes | no |
| Afflicted | 431 | 430 | yes | no |
| Elementalist | 433 | 432 | yes | no |

Afflicted and Elementalist may be later than 8.60; check their wiki pages before adding them.

### Chat channels

8.60 channels that the source has:

| id | name | notes |
|---|---|---|
| 0 | Guild | One per guild. Leaders and vice-leaders talk orange. `src/chat.cpp:318-323,469-474` |
| 1 | Party | One per party (8.4). `src/chat.cpp:326-333` |
| 2 | Tutor | Tutors and up. `data/scripts/chatchannels/tutor.lua` |
| 5 | Advertising | Characters with a vocation. One message per 2 min. `advertising.lua` |
| 6 | Advertising-Rookgaard | Characters without a vocation. `advertising_rookgaard.lua` |
| 8 | Gamemaster | Gamemasters and up. `gamemaster.lua` |
| 9 | Help | Tutors can mute for 1 h. `help.lua` |
| private | Private chat channels | Premium, one per player, ids 100-9999. `src/chat.cpp:335-349` |

8.60 channels that the source does not have: Game Chat, Trade, Trade-Rookgaard,
Rule Violations, NPCs (8.2) and Server Log (8.5). Its ids 3, 4 and 10 are not 8.60
channels.

### Groups

From `data/XML/groups.xml`: player (1), tutor (2), senior tutor (3), gamemaster (4),
community manager (5), god (6). Tutors talk orange in Help. Gamemasters cannot fight,
are ignored by monsters and have no exhaust.
