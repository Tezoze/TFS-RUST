# tfs-rust-parity

Differential parity lab. Each scenario runs twice: once on the 7.72 decompile and once on
TFS Rust. Both runs write the same JSONL trace, and the diff reports the first
divergence in each stream.

```
scenarios/*.scenario   beat-mode scenarios (format: src/scenario.rs)
golden/*.jsonl         decompile traces, made by the oracle and committed
expected/*.txt         current diff report per scenario (checked in CI)
tools/regen-golden.sh  rebuild golden/ with a local oracle build
sim/**/*.scenario      8.0 / 8.60 simulations checked by their `expect` lines (no oracle)
```

## Running it

```sh
cargo run -p tfs-rust-parity --bin parity -- run scenarios/lag_burst.scenario /tmp/rust.jsonl
cargo run -p tfs-rust-parity --bin parity -- diff golden/lag_burst.jsonl /tmp/rust.jsonl
cargo run -p tfs-rust-parity --bin parity -- check            # all scenarios, rewrites expected/
cargo run -p tfs-rust-parity --bin parity -- client /tmp/rust.jsonl   # replay the wire through the client model
cargo test -p tfs-rust-parity                                  # CI replay
PARITY_BLESS=1 cargo test -p tfs-rust-parity --test golden     # accept new reports
```

CI does not need the decompile. The `golden` test runs the Rust side of every scenario,
diffs it against `golden/`, and fails if the report differs from `expected/`. A fix that
removes a divergence fails the test too: review the new report, then bless it.

## Fuzzing

`parity fuzz <out dir> [seconds] [first case] [jobs]` runs random scenarios on both sides
at once and needs a local oracle (`ORACLE` and `RUNTIME`, as for `tools/regen-golden.sh`)
that has the `parity-batch` mode. Half of the cases are built from scratch, half are
committed scenarios with a new seed and edited commands. A case that differs is shrunk to
the fewest lines whose first difference is still the same one, then written with its
report; at most three are kept per group. A case depends only on its number and the
committed scenarios.

`parity fuzz-throws <out dir> [seconds] [first case] [jobs]` does the same with nothing but
object moves: between the floor, body slots, bags and bags in bags, with every count, onto
closed windows, walls and holes, by one or two players.

`parity versus <scenario>...` runs scenarios on both sides and prints the diffs.

A finding is a lead, not a verdict. Known not to be bugs:

- a second ground item laid on the arena's grass;
- a `house` list window labelled `<t1>` against `<p1>`;
- a logout in round 0, which the original counts as lag;
- the window number of a text or house list (`<t1>` against `<t2>`), and a gamemaster's look text;
- things the lab lays where the game never does: an item or a monster on a hole or a trapdoor at
  the start, a wall or a second ground item on a creature's square, a ladder without a map above,
  a chest without a quest number, a depot opened from another square;
- the order in which fields that burn out in the same second vanish;
- a player without a vocation with skills so high that dying overflows them;
- a boss whose loot does not fit it, or a creature with negative hit points;
- a dead or gone player named in a line.

Kept different on purpose: a monster that kicks creatures never kicks itself (the original's can),
and a player writes only into the text window opened last (the original takes any object).

Left as they are, with no effect in the game: the order of a few packets when a player's body goes
away in the same beat as something next to it, and a second "walk cancelled" to a dead player.

The generator adds no monsters where a scenario has an `origin`, a protection zone or a
house: the decompile keeps the real map's zones and houses at an `origin`, the arena of the
Rust side does not. A shrink keeps every setup line of an `origin` case.

## The two sides

**Decompile oracle.** Since 2026-12-10 the oracle is built from the byte-exact
rebuild of the original 18 May 2006 game server (`cipsoft-tibia-77-server-re`), not
from fusion32's tibia-game. It is `parity_oracle.c` plus small hooks in `stdinc.h`
(`rand()` and the heap trace), `cract.c` (`ToDoStart` and `Execute` inserts), `crmain.c`
(`MoveCreatures` pops), `main.c` (`AdvanceGame` and the `parity` CLI) and a few lab
helpers next to the internals they touch. The patch is kept locally (never pushed);
`lab/build.sh` in it builds a 32-bit binary with a modern `g++ -m32`. It must stay
32-bit, because the server keeps ids in `unsigned long`.

The oracle carries only the deviations Tezoze approved, each marked
`PARITY DEVIATION` in its source: pushing another creature up a floor is refused,
`CloseContainer` closes a thrown bag's window at any distance, and NPC words and
numbers start after any character that is not a letter or digit.

It runs headless: no query manager, sockets, shared memory, threads, houses or raids.

Setup:
1. Purge every monster and NPC, then lay the arena at [32016,32016,7].
2. `srand(seed)`.
3. Log each player in through the real login packet (`ReceiveData`, then
   `TConnection::JoinGame`, then `TPlayer::TPlayer`) with first-login defaults.
4. Create each monster with `new TMonster(Race, x, y, z, Home, 0)`. Home is 0 unless the
   scenario puts the monster in a `home`; the oracle then adds a monster home (radius 1)
   at the first member's position.

Then, every beat, it injects that beat's client packets through `ReceiveData`, calls
`AdvanceGame(Delay)`, and writes the state lines.

**Rust runner** (`src/runner.rs`). It drives a headless `GameWorld` the same way:
- The arena is at (32016,32016,7), as in the oracle. `seed_parity_rng(seed)` is applied before setup.
- Players log in through `login::apply_loaded_player` with a first-login record, edited by
  the scenario's player setup lines (below).
- Players log in with `LastLoginTime` 1 on both sides, so neither gets the first-login kit
  or outfit window; the Rust login runs the live login burst and `onLogin`.
- The data pack's Lua is loaded as `run_server` loads it, cut to the `data/lib` stage,
  the scripts interface (`login.lua` and the other creature scripts), weapon
  and spell scripts; vocations come from
  `defs/vocations.lua`. The config sets `learnSpells = true`, as 7.72 always checks the
  spellbook, and `serverName = "Tibia"`.
- Monsters are created with `lua_script_create_monster` (no home, like `/m`). A monster in a
  `home` is then bound to a spawn zone of radius 1 at the first member's position, with
  that home's regen time and max.
- Packets go through the live packet handler (`game_loop::parity_dispatch_packet`).
- Each beat ends with `advance_beat`.

The hooks in `tfs-rust-core` are behind the `parity-trace` feature, which this crate
enables. Each hook costs one thread-local check when no sink is installed.

Arena: grass (type 102, waypoints 150) within `arena R` of the centre, and no ground
anywhere else, so those tiles are not walkable. `hole dx dy` removes one tile's ground.
`item <type> dx dy` lays a map object at setup (type ids are 7.72 TypeIDs on both sides),
and `at <beat> world item|clear ...` adds or removes one mid-run, before that beat's
packets. `watch dx dy` adds a `tile` line whenever the loose objects on that tile change.
Use a non-bank object (for example 1112, a mountain) as a blocker: the oracle leaves bank
objects out of `tile` lines. `move <type> dx dy tx ty [count [stack]]` drags a map
object; `stack` sends a client stack position (a stale view) instead of the object's real one. `movez <type> dx dy tx ty tz` drags to
another floor (`tz` relative), e.g. pushing a player up from three parcels.
`moveinto <type> dx dy <window>` drops a map object into slot 0 of an open container
window (opened with `use`), and `take <type> dx dy <slot> [count]` drags one (or `count` of a stack) into an inventory slot.
`drop <type> <slot> dx dy` drags an inventory object onto the map, and
`shift <type> <slot> <slot>` drags it into another slot.
`world normal|nonpvp|enforced` sets the world type (default normal).
`pathraw <byte>...` sends an auto-walk packet with raw
direction bytes (any 0-255, zero or more); Rust runs it through the live 772 parser.
Player actions are in `src/scenario.rs`; phase 1 added
`move`, `use` and `say` (`say` takes several words, so spells can be cast). `home <label> <regen_s> <max>` declares a monster home, and
`monster <label> <race> dx dy <home>` puts a monster in it.

`look <type> dx dy <stack>` looks at a tile (`CLookAtPoint`); use type 99 and the
creature's stack position (1 on bare grass) to look at a creature.

`usewith <type> dx dy <totype> tx ty` uses an object lying on the map on a map object
(`CUseTwoObjects` with a map source); the slot form `usewith <type> <slot> ...` uses one
from the inventory.

Player setup lines describe a saved character. `premium <p>` makes the account premium
(the oracle sets the `PREMIUM_ACCOUNT` right; Rust gives the account a premium end date no
run reaches). `murder <p> <secs>` saves a murder that many seconds before login (up to 20
lines; `MurderTimestamps`). `radius <m> <r>` gives a monster its own roam `Radius`, as a raid
wave does; it is measured from the tile the monster was created on. The oracle applies them after login, in
this order: `vocation <p> knight|paladin|sorcerer|druid` (`SetProfession`), `level <p> <n>`
(exactly at the level; speed and capacity get what `TSkillLevel::Jump` would have added),
`hp <p> <cur> <max>`, `mana <p> <cur> <max>`, `learn <p> <words...>` (marks the spell
known), `skill <p> fist|club|sword|axe|distance|shielding|magic <n>` (`TSkill::Load` at the
level, no progress), then `equip <p> head|neck|bag|torso|right|left|legs|feet|finger|ammo
<type> [count]` (created in the slot). The Rust runner writes the same values into the
player record and its `player_items` and `player_spells` rows. A skill far above what the
vocation can reach overflows `GetExpForLevel` in 7.72; give a vocation first.

A `wire` line turns on the wire stream for that scenario. A `minfo` line adds `mi`
lines for monsters to the state stream.

## The client model

Matching bytes are only as good as the scenarios that produce them, and one server-side
note can be wrong without changing a byte until much later. `src/client_model.rs` is a
second check that needs no decompile trace: it replays each player's `wire` stream the
way the 7.72 client applies it (an 18x14x8 map of object stacks, the creatures on it, map
scrolls and floor changes) and reports what a real client would show wrongly or log as
an error:

- a creature added or drawn while it already stands somewhere on the map (a second,
  frozen body),
- a change, delete or move for a stack position that holds nothing, or a move onto a
  field without ground,
- a known-creature entry (0x62, 0x63) for a creature the client was never told about,
- a forgotten creature id that is still on the map, more than ten objects on a field, a
  position outside the map, an unknown object type, an unknown packet.

The `golden` test runs it over the Rust side of every scenario and over every committed
decompile trace, which also keeps the model honest against the original server.

## Trace schema

Each line is a flat JSON object with `b` (the beat; 0 is setup) and `k` (the kind). The
full table is in `src/trace.rs`.

- `ins` / `pop` (heap stream): ToDo heap keys, in ms since setup. `ran` says whether
  `Execute` did any work.
- `rng`: every raw glibc `rand()` value, in draw order.
- `st` (state stream): position relative to the centre, look direction, hit points,
  client speed and attack target, and mana (`mp`) for players. A line is written only when
  a creature's state changes. `tile` lines (items on watched tiles) are part of the same
  stream, and so are `mi` lines (with `minfo`): a monster's body objects as
  `[slot,type,count]`, the objects in its body containers, its level experience (`lx`),
  its fist skill and experience (`fist`) and its learning points (`lp`), written when they
  change.
- `wire` (only with the `wire` directive): the bytes each player's client got in a beat, as
  hex, with every 4-byte creature id written as its label. The oracle records what
  `SendAll` sends; Rust records what the connection's output buffer flushes. A mismatch
  shows the first differing byte with some context.

Creatures are named by their scenario label. Any creature the scenario does not name
appears as `?<id>`, which is itself a divergence.

## Known gaps in the harness itself

- `TConnection::Connect` draws one `rand()` for the XTEA padding seed. The oracle has no
  socket, so it skips that draw. A real 7.72 login moves the RNG stream by one per
  connection.
- 7.72 reads at most one packet per connection per `ReceiveData` pass, and runs several
  passes per beat. The oracle runs all of a connection's packets for a beat together,
  with connections in login order.
- The 772 minute arm runs on a pinned real clock on both sides: 12:00 UTC at round 0
  (or the scenario's `clock HH:MM`), one second a round. In the lab it runs only the
  daily reboot warnings (`RebootTime` 09:00, `Reboot` false); `RefreshCylinders`, the
  player list, saves, kill statistics and the reboot itself are skipped on both sides.
- Two-object use while exhausted needs inventory setup, which the scenario format does
  not have yet.
- The oracle has no sockets, so it runs the ping and idle arms of
  `TConnection::Process` (`ParityProcessConnections`), and Rust does the same in the lab.
  The lab's clients never answer a ping, so the lost-connection logout is off on both
  sides. `idle_772_logout` uses `lag` beats to fast-forward the 15 idle minutes.
- Ambient light comes from the wall clock in both servers; both sides pin it to noon.
- 7.72 checks the player record when it writes the player list every five minutes; Rust
  checks it at login. The lab sets the record out of reach so neither side prints it.
- Monster names in the data pack now use their 7.72 spelling; a few monsters that 7.72
  does not have (the coloured butterflies, `Illusion`) keep theirs.
- The 7.72 gamemaster outfit right (`GAMEMASTER_OUTFIT`) has no group flag in the pack, so
  the login outfit check leaves gamemaster accounts alone.
- The Rust `AutoWalk` packet carries its steps last-first, as the 772 parser produces
  them; the runner reverses the scenario's `path` to match.

## More scenario lines

- `clock HH:MM` sets the real time at round 0 for the minute arm (default 12:00).
- `guild <player> <guild> [rank] [title]` gives a player a guild membership (`_` is a
  space, `-` an empty field).
- `text dx dy <type> <text>` puts text on a map object, such as a name door's list
  (`_` is a space, `|` a line break).
- A `house` guest written `=<rule>` is a raw guest-list line (`_` is a space), such as
  `=!Parity_p3` or `=*@Blue_Moon`.
- `at N world raid <race> dx dy <spread> <min> <max> <lifetime> <radius> [message]`
  queues an attack wave due this round; the next `ProcessMonsterRaids` runs it. The oracle
  drops the raids its runtime files scheduled at startup.
- `send <token>...` sends any client packet: `u8:N`, `u16:N`, `u32:N`, `str:text`
  (`_` is a space, `\n` a line break), `name:<label>` (a player's name), `id:<label>`
  (a creature id), `pos:dx:dy[:dz]`, `inv:<slot>`, `cont:<window>:<slot>` and
  `text:<N>` (the id of the Nth text window the player was sent).
- `vocation` also takes the promoted `elite_knight`, `royal_paladin`,
  `master_sorcerer` and `elder_druid`; `skill` also takes `fishing`.
- `attr dx dy <type> keynumber|keyholenumber|doorlevel <n>` sets a number on a map
  object laid with `item`.
- For a liquid container, the `equip` count is the liquid type on both sides, so no
  count (or 0) is an empty one.
- Chat channels come from `data/scripts/chatchannels`, as `run_server` loads them.

## Simulations (8.0 / 8.60)

8.0 and 8.60 have no decompile oracle, so their scenarios check themselves: a scenario
under `sim/**/*.scenario` names its version and says what it expects after each beat.

```
sim/800/*.scenario   8.0 simulations
sim/860/*.scenario   8.60 simulations
sim/772/*.scenario   7.72 counterparts (negative cases of an 8.x rule)
```

Area directories (`sim/860/spells`, `runes`, `potions`, `buffs`, `conjure`, `weapons`, and the
same under `sim/800`) hold one scenario per feature. A long `lag` beat moves the clock but
runs the round arms once, so condition timers do not skip ahead: run the beats (20 a second)
to see a 10-minute potion run out.

```sh
cargo run -p tfs-rust-parity --bin parity -- sim sim/860/shop_rachel_buy.scenario   # ok/FAIL per line
cargo run -p tfs-rust-parity --bin parity -- sim sim/860/*.scenario --trace /tmp/t.jsonl
cargo test -p tfs-rust-parity --test sim                                          # every sim/ scenario
```

The `sim` test fails on any failed `expect` line, a scenario that cannot be parsed or run,
or a simulation with no `expect` line. Simulations have no golden trace and no expected
report; the parity scenarios in `scenarios/` are unchanged (their default is 7.72).

### `version`

`version 772|800|860` (default 772). For 800 and 860 the runner uses, as `run_server`
does for that version:

- the item catalog (`ItemDatabase::load_version`); scenario item ids (`item`, `equip`, `use`,
  `buy`, `carries` ...) are catalog ids of that version (8.60: new items are their 8.60
  id, or 20000 + id where the id was taken; `docs/860/ITEM_IDS_860.md`). The client
  commands put the client's own id on the wire (`wire_id_for_server`);
- the monster pack with the overlays (`DataPaths::for_version`), and the same overlays
  for every Lua loader: scripts interface, chat channels, actions, movements, talkactions,
  weapons, spells, NPCs and `npc/lib`; `CLIENT_VERSION`
  is set for the scripts;
- `load_mechanics` for the version (`data/formulas/<v>.lua`) and `inject_era_formulas`;
- `Codec::from_version`, so the login burst and everything after it is that client's
  wire (`login::apply_loaded_player` and the login packets follow the codec);
- the client packets: every command is encoded as that client sends it (8.60:
  `docs/860/CLIENT_860_SEND.md`; the attack sequence, the renumbered talk modes, the
  `u32` shared-experience flag) and parsed by the live parser of that version. A command
  the parser refuses fails the run with its bytes. `send` and `pathraw` bytes go through
  the same parser (and are dropped when refused, as in 7.72).

`npc <label> <name> dx dy` finds a 7.72 `.npc` import first, then a script `<name>.lua`
in the version's `npc/scripts` (overlays included); otherwise `<name>` is the NPC's name
(`_` for a space), for NPCs that exist only in an overlay.

Setup lines for the 8.x economy scenarios (Rust only, the oracle has no such state):

| line | sets |
|---|---|
| `balance <player> <gold>` | the saved bank balance (`players.balance`) |
| `sex <player> female\|male` | the character's sex (default male), for NPC lines that depend on it |
| `town <id> <name> <dx> <dy>` | a town (`_` for a space) with its temple on that arena square, e.g. `Island_of_Destiny` |

The lab has no database: a bank transfer to a name nobody online has is answered after its
beat as "no such character" (`GameWorld::answer_bank_lookups_without_database`), so the
banker says so and the gold goes back. NPCs answer after their current wait (the 7.72 reply
delays), so scenarios leave about 100 beats between lines to one NPC.

On 7.72 the old commands still build their packets directly, so the parity traces do
not move; the commands below go through the 7.72 parser.

### More player commands

All after `at <beat> <player>`; `<slot>` is a body slot or `win<W>.<S>`, `<label>` is
another player.

| command | packet |
|---|---|
| `use <type> <slot>` | use a carried object (`0x82`) |
| `whisper`, `yell <words...>` | talk modes 2 and 3 |
| `npcsay <words...>` | the 8.2 NPC channel (`TALK_TO_NPC`; refused before 8.2) |
| `channelsay <id> <words...>` | channel talk |
| `private <label> <words...>` | private message |
| `openchannel <id>`, `closechannel <id>`, `channels`, `closenpc` | `0x98`, `0x99`, `0x97`, `0x9E` |
| `buy <type> <amount> [subtype] [ignorecap] [backpacks]` | NPC shop purchase (`0x7A`) |
| `sell <type> <amount> [subtype] [equipped]` | NPC shop sale (`0x7B`) |
| `lookshop <type> [subtype]`, `closeshop` | `0x79`, `0x7C` |
| `party invite\|join\|revoke\|pass <label>`, `party leave`, `party share on\|off` | `0xA3`-`0xA8` |
| `report name\|statement\|<n> <reason> <label> [comment [translation [statement]]]` | 8.60 rule-violation report (`0xF2`) |
| `violation <label> <reason> <action> [comment [statement [ip]]]` | gamemaster banishment (`0xE7`) |
| `bugreport <words...>` | `0xE6` |
| `rotate <type> dx dy` | `0x85` |
| `outfit <look> <head> <body> <legs> <feet> [addons]` | `0xD3` (addons from 8.0) |
| `questlog`, `questline <id>` | `0xF0`, `0xF1` |
| `vip add\|remove <label>` | `0xDC`, `0xDD` |
| `closetrade` | `0x80` |
| `relog` | no packet: the player logs in again (new connection) from what their last `logout` saved (`build_player_save_data`, refreshed each beat until they leave the map; conditions, buffs and skill potions included). Needs an earlier `logout` that went through, or a death: the lab keeps the save the death writes (`GameWorld::save_capture`: losses, spent blessings, temple position, respawn hit points and mana, what the corpse did not take), so the dead player's record can be checked after the relog. |

One-word texts (`comment`, `translation`) read `_` as a space and `-` as empty. A report
`<label>` written `=<Name>` sends that name as typed (`_` is a space) instead of a lab
player's, for reports of NPCs and creatures.

### More setup lines

| line | sets |
|---|---|
| `stamina <player> <minutes>` | the stamina the player logs in with (default 2520) |
| `offline <player> <seconds>` | the player logged out that long ago: the login applies the offline stamina regeneration (a relog after that time) |
| `bless <player> <mask>` | the blessings bit mask (31 = all five) |
| `world optional\|open\|hardcore` | the 8.53 names of `nonpvp`, `normal`, `enforced` |
| `stow <player> <type> [count]` | an object inside the container in the bag slot (needs an `equip <player> bag <container>` line; file order is container order) |

`at <beat> world lua <code...>` runs a Lua chunk in the version's script runtime at that
beat (`lua::scope::run_lua_chunk`); `$<label>` in the code becomes that creature's Lua id,
e.g. `at 5 world lua Creature($m1):addHealth(-100)` or `Player($p1):addExperience(2500, true)`.
The lab loads `data/XML/quests.xml` (the quest log). The slot name `hotkey` in `use`,
`useon` and friends sends the 7.8 hotkey position (`0xFFFF`, y 0, z 0): the server finds
the object anywhere on the player, as a hotkey does.

### `expect`

```
expect <beat>[..<beat>] [not] <subject> [not] <check>
```

The line is checked after its beat (beat 0 is the end of setup, after the login burst).
With a range `3..6`, state is checked after beat 6, packets and texts are looked for in
beats 3 to 6, and `delta` compares the value after beat 6 with the value before beat 3's
packets. `not` inverts the check; a line about a creature that is no longer on the map
fails (except `alive` / `dead`). `<op>` is `= != < <= > >=`; a bare number means `=`.
`<subject>` is an actor label or `tile <dx> <dy> [<dz>]`.

| check | passes when |
|---|---|
| `<stat> [delta] [<op>] <n>` | `hp maxhp mana maxmana level exp soul stamina speed balance cap freecap maglevel fist club sword axe distance shielding fishing`, the progress `fisttries clubtries swordtries axetries distancetries shieldingtries fishingtries manaspent`, or the level the client is shown, with equipment, 8.4 buffs and skill potions: `shownfist shownclub shownsword shownaxe showndistance shownshielding shownfishing shownmagic`. `magpercent` is the magic level progress the player data shows, `blessings` the bit mask. `speed` is what the client is told; `cap` and `freecap` are in the server's units. Monsters have `hp`, `maxhp` and `speed`. |
| `pos <dx> <dy> [<dz>]` | the creature stands there (relative to the arena centre) |
| `condition <type>` | a condition of the type is active: `poison fire energy bleeding haste paralyze outfit invisible light manashield infight drunk exhaust_weapon exhaust_combat exhaust_heal exhaust_group muted channel_muted yell_ticks attributes freezing dazzled cursed pz regeneration` |
| `skull none\|yellow\|green\|white\|red\|black\|orange` | the skull (a player's as it sees itself) |
| `slot <slot> <type> [[<op>] <n>]`, `slot <slot> empty` | the inventory slot holds that type (and amount) |
| `carries <type> [[<op>] <n>]` | that many of the type in the body slots and the containers in them (default `>= 1`) |
| `storage <key> [<op>] <n>` | the player storage value (-1 when unset) |
| `alive`, `dead` | on the map with hit points, or gone / dead |
| `hears [<filter>] <text...>` | a text message (`0xB4`) or speech (`0xAA`) the player got contains the text (case sensitive). Filters: `msg`, `msg:<class>`, `talk`, `talk:<mode>` (wire numbers of the scenario's version, after the 8.40 renumbering), `from:<label>` (speech by that creature) |
| `channel <id>` | the player is in the chat channel |
| `got <opcode>` | a packet starting with the opcode (`0x7a`) went to the player; the server queues one message per packet, so the login burst at beat 0 counts as its first opcodes only |
| `got <opcode> <bytes...>` | such a packet whose bytes after the opcode contain the sequence: hex bytes (`05`, `0x05`), `@<label>` (that creature's `u32` id) and `'<text>'` (the text's bytes, `_` a space, no length): `got 0x91 @p1 06`, `got 0xf2 'Your_report_has_been_sent.'` |
| `has <type> [[<op>] <n>]` | (tile) objects of the type on the tile, default `>= 1` |
| `holds <type> [[<op>] <n>]` | (tile) the same, counting what lies inside containers on the tile (a corpse) |
| `around <r> <race> [[<op>] <n>]` | (tile) living monsters of the race (`_` a space) within `r` squares of the tile, same floor (default `>= 1`); for respawns |
| `stacks <type> [[<op>] <n>]` | separate carried objects of the type (body slots and the containers in them): `stacks 3031 = 1` after an auto-stack |

A failed line prints what was seen:

```
FAIL sim_860_shop_rachel_buy:19 `expect 200 p1 carries 3031 = 40`: carries 55 of 3031
```

### Examples

- `sim/860/spell_light_healing_cost`: a druid casts `exura`; mana drops by the 8.60 cost
  (20, where 7.72 charged 25) and the magic effect goes out.
- `sim/860/potion_health`: a health potion used on oneself heals 125-175 and says "Aaaah...".
- `sim/860/shop_rachel_buy`: `hi` to Rachel, `trade` in the NPC channel opens the shop
  window (`0x7A`), buying a health potion costs her 45 gp.
- `sim/860/party_channel_share`: party invite and join, the 8.4 party channel, shared
  experience (`u32` flag) and Game-Chat.
- `sim/800/weapon_level_penalty`: a level-20 knight wields a level-30 fire sword (8.0
  rule); the look says so and the hits train the sword, not the fist.
- `sim/800/client_commands`, `sim/860/client_commands`: VIP, quest log, channel list,
  bug report and the 8.60 report packet through each version's parser.
- NPCs and economy, one file per feature: `sim/860/npc_channel` (private answers, many
  players, closing the tab; `sim/800/npc_channel` the open answers of 8.0), `sim/860/trade`
  (buy, sell, buy in backpacks at 20 gp each, money / capacity refusals, 8.60 prices, fluid
  subtypes), `sim/860/bank` and `sim/800/bank` (deposit, withdraw, the 8.60 capacity rule,
  transfers and their refusals, junior accounts, coin change; `bank/bankers` the eight
  added bankers and Tesha), `sim/800/busy` (busy captains and healers on 8.0, 7.72
  negative), `sim/860/blessings` (price by level at the five blessers, Hardcore PvP,
  Henricus), `sim/860/houses` and `sim/800/houses` (kits, shutters, bed kits, protected
  yards), `sim/860/marriage`, `sim/860/destiny` (the Oracle's level rule and trip).
- `sim/860/party`, `sim/860/chat`, `sim/860/stamina`, `sim/860/pvp` (and the same
  folders under `sim/800`, mostly the negative cases): shared experience (bonus, level,
  range and activity rules, the shields on the wire), the party channel and loot messages,
  the trade channels, name / statement / bot reports and the Rule Violations channel,
  stamina (half experience, none at 0, minutes per kill, no loot, the premium bonus,
  offline regeneration), and the PvP rules from 8.41 to 8.60 (attack delay, Optional PvP
  walk-through, stacking, self-defence and party PZ blocks, icons, black skull, kill
  credit, Hardcore PvP, blessings and item loss, field durations, true invisibility).
- `sim/860/death`, `sim/800/death`: a player's death played out to the relog: the 8.41
  curve (levels 20, 50, 100; magic level and fishing lose the same percent), blessings and
  promotion, item loss by blessing count (fixed seed), red and black skull (40 hit points,
  no mana), the amulet of loss, Hardcore PvP; on 8.0 the flat 10 / 7 % minus 1 % a
  blessing, containers always lost, the 7.9 empty bag and `0x28` dialog
  (`no_bag_no_dialog_772` is the 7.72 side).
- `sim/860/monsters`, `sim/860/combat`, `sim/860/items` (and the same folders under
  `sim/800`): 8.60 creature hit points and experience, element modifiers and the ice, holy
  and death immunities, loose loot and the loot message, loot protection, skinning, dusting,
  ice carving, slime, weapon element, level, vocation and defense-modifier rules, one shield,
  armor requirements, spear range and return, burst arrows, shrines and enchanted weapons,
  swimming, the jewelled backpack. `sim/860/autostack`, `runes`, `quests`, `scripts`,
  `text`, `conditions`, `spells` and `items` (and under `sim/800`): 8.60 auto-stacking
  (pick-up, NPC change and food, skinned products), stackable runes and their weights,
  hotkey use on battle-list targets, the written date, the quest log and its update
  message, tutorial hints and map marks from Lua, quest experience, spawn blocking, 8.0
  rune damage and unchanged healing, strikes on the current target, might ring and silver
  amulet protection, cheese stacking, snap-back, the 8.10 elemental conditions, the
  attack delay after stairs. A `version 772` scenario under `sim/800` (`*_772`) is the
  7.72 side of an 8.0 rule (it must not happen there).

### Not supported yet

- No oracle: an `expect` line is only as right as the source it was written from (cite
  the wiki revision or the client RE in the scenario's comment).
- The arena is grass: 8.x map features (new grounds, houses on the real 8.60 map) need
  `item` lines with catalog ids, as the parity scenarios do.
- No login-server or character-list step: players enter through `apply_loaded_player`
  with the version's codec, not through the 8.60 RSA/XTEA handshake.
- `got` sees the first opcode of each queued packet only; `hears` matches raw bytes, so a
  text with Latin-1 letters can only be matched by an ASCII part of it.
- No `expect` for container windows, the shop list contents, outfits or VIP state (check
  their opcode with `got`, or a text with `hears`); the quest log contents are checked as
  `got 0xf0 ...` / `got 0xf1 ...` bytes. Charges of a non-stackable object (8.0 runes,
  rings) are not visible to `slot` / `carries` (they count objects).
- Market, mounts and other 9.x/10.x packets are not commands (1098 is not a lab version).

## Coverage (2026-12-10)

1,371 scenarios. By area: 773 moveuse rules (`mu_*`), 121 monster races and monster
behaviour (`monster_*`, one per race the lab can name), 58 player spells (every 7.72
spell words), 53 teleports, 36 summons, 31 stack moves (`stack_*`, one per way a stack is merged or split), 26 movement, 22 depots, 21 pushes, 19 NPCs,
14 items, 11 runes, 9 PvP, and smaller sets for talk modes, containers, party, buddy
list, outfits, turning objects, trade, conditions and gear, death, text and mail,
weapons, keys and level doors, fishing, beds, fluids, chat channels, gamemaster requests,
raid waves, reboot warnings, guilds, house guest rules, name doors, trade cancels and idle logout.

Not covered yet: the rest of the minute arm, raid files and their scheduling (`LoadMonsterRaids`),
raid inventory items, house rent and evictions (the oracle runs no `ProcessHouses`), and the butterfly
races (their names are ambiguous in the lab).

The lab runs the chat channel scripts' `canJoin` and `onSpeak` hooks, as `run_server`
does. A lab player starts in the base outfit 7.72 `CheckOutfit` gives, so a gamemaster
account (which keeps its saved outfit in Rust) logs in looking the same on both sides.

## Blessed differences

These scenarios are blessed as differing, so the golden test passes while they wait:

| scenarios | reason |
|---|---|
| `mu_use_1909`-`1928`, `mu_sep_1900`-`1904`, `mu_col_1905`-`1908` | moveuse.dat marks the rule "OUTDATED"; the map no longer has the setup |
| `mu_col_1018`-`1021`, `1033`, `1126`-`1129`, `1311`, `1390`, `1391`, `1529`, `1530` | lab artifacts: the collision fires while the lab lays the setup, or needs map state the arena lacks |
| `mu_sep_1851` | the Edron demon scroll is Tezoze's own `createMonster` design |
| `mu_use_308` | Mintwallin lever: the rule's map setup is probably outdated |
| `npc_reply_latin1` | the prisoner's Latin-1 reply and its talk delay |

## Results (2026-12-07)

| scenario | heap | rng | state | wire |
|---|---|---|---|---|
| walk_path_from_rest | match | match | match | match |
| go_spam_during_step | match | match | match | match |
| stop_mid_walk | match | match | match | match |
| monster_idle_roam | match | match | match | match |
| lag_burst | match | match | match | match |
| two_players_same_beat | match | match | match | match |
| attack_while_walking | match | match | match | match |
| chase_target_unreachable | match | match | match | match |
| target_steps_away | match | match | match | match |
| target_steps_out_of_reach | match | match | match | match |
| move_item_while_walking | match | match | match | match |
| use_item_while_walking | match | match | match | match |
| talk_while_walking | match | match | match | match |
| walk_during_use_wait | match | match | match | match |
| follow_fleeing_target | match | match | match | match |
| follow_target | match | match | match | match |
| kite_rat_melee | match | match | match | match |
| cyclops_quad_chase | match | match | match | match |
| cyclops_uloop_kite | match | match | match | match |
| dual_cyclops_chase | match | match | match | match |
| home_death_timer_running | match | match | match | match |
| melee_sword_armor | match | match | match | match |
| melee_fight_modes | match | match | match | match |
| spell_healing | match | match | match | match |
| spell_attack | match | match | match | match |
| spell_conjure | match | match | match | match |
| condition_poison | match | match | match | match |
| field_fire_walk | match | match | match | match |
| wire_walk | match | match | match | match |

The last four were ported from the old `tfs-rust-sim` chase harness, which is now
deleted. Getting them to match fixed four engine gaps: monster loot was rolled in the
wrong order (the data pack lists it last-first), spectators of a step were visited in the
wrong order (7.72 walks 16×16 block chains, newest arrival first), a monster dropped its
target on the killing blow, and an attack on a removed target did not yield. In
`cyclops_quad_chase` the cyclopes kill p1, so it also covers death and removal.

`home_death_timer_running` (round 4) has two rats in one home stray out of range and log
out while p1 attacks one of them. It fixed three gaps: the Rust respawn drew a random
respawn delay on every death, where 7.72 draws only when the home timer is idle
(`NotifyMonsterhomeOfDeath`); `StopAttack(0)` also dropped a monster's `Target` and a
monster attack turned it toward the target, neither of which 7.72 does; and a player
whose target vanished waited 1000 ms, where the 7.72 `Execute` catch clears and yields.

The melee scenarios (round 4) give players a vocation, skills and gear; they matched as
soon as the setup did, so the close-combat formulas, fight modes, armor and fleeing hold.
The spell scenarios fixed five gaps. Healing, utility and rune-making spells exhaust for
1000 ms in 7.72 (`CheckMana(..., 1000)` in `Heal`, `Enlight`, `CreateFood`, `RuneSpell`
and others), but their scripts had no cooldown, so Rust used 2000; 53 scripts now say
1000. A spell's damage roll (`ComputeDamage`: base plus `random(-Variation, Variation)`,
then the level and magic-level scale) happens before `CheckMana`, so a cast without
enough mana still draws it, and Rust rolled between the scaled ends once per target
instead of once per cast. Food was rolled with Lua's `math.random`; it is now native
(`rand() % 2 + 1` foods, each `rand() % 7`). Rune making converts the right hand first,
and with no blank rune in either hand it fails before any mana is spent.

Two early gaps were harness artifacts, now fixed: the oracle handed the players the
first-login newbie kit (`TPlayer::LoadInventory`), which changed the damage, and the Rust
trace logged `attack_target` where the oracle logs `TMonster::Target` (Rust `follow_target`).

`condition_poison` (a poison spider on p1) and `field_fire_walk` (p1 walks over fire,
energy and poison fields, which also decay) matched as soon as they ran.

`wire_walk` compares the bytes of every packet: two players log in, walk, talk, and a rat
chases them. It fixed six gaps. The login burst now follows `TPlayer::TPlayer`: the energy
effect right after the map, `0x78` only for slots that hold an item (Rust sent `0x79` for
each empty one), player data, ambient light, the player's light to every spectator (Rust
broadcast it before the player was on the map), skills, `0xA2` only when the state is not
zero, then the buddy list; `login.lua` now sends the one 7.72 login message
(`TALK_LOGIN_MESSAGE`, "Your last visit in Tibia: ..." with the server name for
"Tibia"). A login now resets an outfit outside the player's sex range to the base outfit
in colours 78/69/58/76 (`CheckOutfit`). Talk sends statement id 0 to every client
without the log-communication right (`LogListener`), and a monster's speech takes no
statement id. A monster's `Rotate(Target)` is announced even when its direction does not
change. A melee hit for 0 marks the attacker on the victim's screen before the puff, as
`TCreature::Damage` does. Monster names use their 7.72 spelling ("rat", not "Rat").
The lab's Lua clock reads UTC, as the oracle runtime does.

Every scenario now compares packet bytes too (a `wire` line in each). Turning that on
fixed these gaps:

- `TCreature::Damage` order: the hitpoint bar and player data, hit effect, damage text,
  pool, the victim's "You lose N hitpoints due to an attack by a rat." (a status message,
  `0x15`, naming the monster with its article), player data, then after any death the
  bar once more; `Death()` itself sends no bar, and a player whose connection `Die()`d
  hears no further health bars (`AnnounceChangedCreature` skips non-game connections).
- `TPlayer::Death`: player data and "You are dead." first, then the losses in 7.72 order
  (level, magic level, shielding ... fishing), each sending only when its progress moved.
  A dead player lies in the human corpse for their sex (4240 or 4247), which decays.
- State icons: re-arming a running poison, fire or energy timer first sends the state
  without it (`SetTimer` calls `DelTimer`, both call `CheckState`), and a timer whose last
  tick ran shows no icon. Field collisions run after the mover's own move packets, and
  the periodic damage comes before the instant hit, as in the "Trap Damage" rules.
- "Target lost." is the 7.72 text for `TARGETLOST`; monster talk is `TALK_ANIMAL_LOW`
  (`0x10`) and carries the article ("an orc").
- Spells: `CheckMana` sends player data for mana and for soul separately, then for the
  magic level only when it moved; a refused cast puffs before its message. Area spells
  visit tiles one at a time (field, creatures, effect) in 7.72 order: `Circle` rings for
  circle spells, forward then across for beams and waves. Food costs one soul. Arrows and
  bolts go through `CreateAtCreature` (first free body slot, then a body container, then
  the floor) with the blue effect, and food the same way. Rune making changes the blank
  in place, the second hand pays its own mana and soul, and one effect follows; the
  `MAGICITEM` text is "A magic item is necessary to cast this spell.".
- Skills: the skill and magic-level packets go out only when a level or percent moved,
  with one advance message.

Set `RUST_LOG` (for example `chase=trace,tfs_rust_core::creature_todo=debug`) to see the
core's tracing on stderr when chasing a divergence.
