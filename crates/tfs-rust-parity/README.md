# tfs-rust-parity

Differential parity lab. Each scenario runs twice: once on the 7.72 decompile and once on
TFS Rust. Both runs write the same JSONL trace, and the diff reports the first
divergence in each stream.

```
scenarios/*.scenario   beat-mode scenarios (format: src/scenario.rs)
golden/*.jsonl         decompile traces, made by the oracle and committed
expected/*.txt         current diff report per scenario (checked in CI)
tools/regen-golden.sh  rebuild golden/ with a local oracle build
```

## Running it

```sh
cargo run -p tfs-rust-parity --bin parity -- run scenarios/lag_burst.scenario /tmp/rust.jsonl
cargo run -p tfs-rust-parity --bin parity -- diff golden/lag_burst.jsonl /tmp/rust.jsonl
cargo run -p tfs-rust-parity --bin parity -- check            # all scenarios, rewrites expected/
cargo test -p tfs-rust-parity                                  # CI replay
PARITY_BLESS=1 cargo test -p tfs-rust-parity --test golden     # accept new reports
```

CI does not need the decompile. The `golden` test runs the Rust side of every scenario,
diffs it against `golden/`, and fails if the report differs from `expected/`. A fix that
removes a divergence fails the test too: review the new report, then bless it.

## The two sides

**Decompile oracle.** This is `parity_oracle.cc` plus small hooks in `cract.cc`
(`ToDoStart` and `Execute` inserts), `crmain.cc` (`MoveCreatures` pops), `common.hh`
(`rand()`) and `main.cc` (`AdvanceGame` and the `parity` CLI). It lives on the local
`parity-oracle` branch of `reference/cipsoft-772/tibia-game-master` and is never pushed.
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
  the scripts interface (`login.lua` and the other allowlisted creature scripts), weapon
  and spell scripts and the natively compiled spells; vocations come from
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
objects out of `tile` lines. Player actions are in `src/scenario.rs`; phase 1 added
`move`, `use` and `say` (`say` takes several words, so spells can be cast). `home <label> <regen_s> <max>` declares a monster home, and
`monster <label> <race> dx dy <home>` puts a monster in it.

Player setup lines describe a saved character. The oracle applies them after login, in
this order: `vocation <p> knight|paladin|sorcerer|druid` (`SetProfession`), `level <p> <n>`
(exactly at the level; speed and capacity get what `TSkillLevel::Jump` would have added),
`hp <p> <cur> <max>`, `mana <p> <cur> <max>`, `learn <p> <words...>` (marks the spell
known), `skill <p> fist|club|sword|axe|distance|shielding|magic <n>` (`TSkill::Load` at the
level, no progress), then `equip <p> head|neck|bag|torso|right|left|legs|feet|finger|ammo
<type> [count]` (created in the slot). The Rust runner writes the same values into the
player record and its `player_items` and `player_spells` rows. A skill far above what the
vocation can reach overflows `GetExpForLevel` in 7.72; give a vocation first.

A `wire` line turns on the wire stream for that scenario.

## Trace schema

Each line is a flat JSON object with `b` (the beat; 0 is setup) and `k` (the kind). The
full table is in `src/trace.rs`.

- `ins` / `pop` (heap stream): ToDo heap keys, in ms since setup. `ran` says whether
  `Execute` did any work.
- `rng`: every raw glibc `rand()` value, in draw order.
- `st` (state stream): position relative to the centre, look direction, hit points,
  client speed and attack target, and mana (`mp`) for players. A line is written only when
  a creature's state changes. `tile` lines (items on watched tiles) are part of the same
  stream.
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
- The 772 minute arm runs on the wall clock in both servers. The oracle skips it.
  Scenarios stay under 30 rounds, so the Rust arm never fires either.
- Two-object use while exhausted needs inventory setup, which the scenario format does
  not have yet.
- A `turn` packet runs at once in Rust; 7.72 queues it (`CRotate`: `ToDoRotate` then
  `ToDoStart`), so it adds a heap entry and can change the order of equal heap keys.
  Spell scenarios avoid turns until that is fixed.
- A second rune from the other hand costs soul in 7.72 (its own `CheckMana`); Rust
  charges only its mana. Soul is not traced.
- 7.72 checks the player record when it writes the player list every five minutes; Rust
  checks it at login. The lab sets the record out of reach so neither side prints it.
- Monster names in the data pack now use their 7.72 spelling; a few monsters that 7.72
  does not have (the coloured butterflies, `Illusion`) keep theirs.
- The 7.72 gamemaster outfit right (`GAMEMASTER_OUTFIT`) has no group flag in the pack, so
  the login outfit check leaves gamemaster accounts alone.
- The Rust `AutoWalk` packet carries its steps last-first, as the 772 parser produces
  them; the runner reverses the scenario's `path` to match.

## Results (2026-12-07)

| scenario | heap | rng | state | what differs |
|---|---|---|---|---|
| walk_path_from_rest | match | match | match | |
| go_spam_during_step | match | match | match | |
| stop_mid_walk | match | match | match | |
| monster_idle_roam | match | match | match | |
| lag_burst | match | match | match | |
| two_players_same_beat | match | match | match | |
| attack_while_walking | match | match | match | |
| chase_target_unreachable | match | match | match | |
| target_steps_away | match | match | match | |
| target_steps_out_of_reach | match | match | match | |
| move_item_while_walking | match | match | match | |
| use_item_while_walking | match | match | match | |
| talk_while_walking | match | match | match | |
| walk_during_use_wait | match | match | match | |
| follow_fleeing_target | match | match | match | |
| follow_target | match | match | match | |
| kite_rat_melee | match | match | match | |
| cyclops_quad_chase | match | match | match | |
| cyclops_uloop_kite | match | match | match | |
| dual_cyclops_chase | match | match | match | |
| home_death_timer_running | match | match | match | |
| melee_sword_armor | match | match | match | |
| melee_fight_modes | match | match | match | |
| spell_healing | match | match | match | |
| spell_attack | match | match | match | |
| spell_conjure | match | match | match | |
| condition_poison | match | match | match | |
| field_fire_walk | match | match | match | |
| wire_walk | match | match | match | wire: match |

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

Set `RUST_LOG` (for example `chase=trace,tfs_rust_core::creature_todo=debug`) to see the
core's tracing on stderr when chasing a divergence.
