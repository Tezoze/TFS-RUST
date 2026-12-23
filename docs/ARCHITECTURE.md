# Architecture

TFS Rust splits the server into an asynchronous I/O side and a single game thread
that owns the world. This page explains how a packet travels through the server and
where each concern lives.

## Threads

```
            ┌──────────────── I/O runtime (Tokio, 2 workers) ────────────────┐
 client ──▶ │ login server :7171   game server :7172   MariaDB (SQLx)        │
            │   RSA / XTEA, framing, per-version codec, account and saves    │
            └───────────────┬─────────────────────────────▲──────────────────┘
                            │ GameCommand (mpsc)          │ encoded packets
            ┌───────────────▼─────────────────────────────┴──────────────────┐
            │ game thread: GameWorld (slotmap), beat loop, ToDo queues,      │
            │ AI, combat, decay, spawns, Lua (LuaJIT)                        │
            └────────────────────────────────────────────────────────────────┘
```

- **I/O runtime** (`tfs-rust-net`, `tfs-rust-db`). Accepts connections, decrypts and
  parses packets, and runs database queries. It never touches world state.
- **Game thread** (`tfs-rust-core`). A named OS thread with its own current-thread
  runtime. It owns `GameWorld` and every creature, item and tile. Commands arrive over
  a channel and are applied one at a time, so the simulation is deterministic and
  needs no locks. Database work started from the game thread is handed back to the
  I/O runtime.

## The game loop

The loop in `crates/tfs-rust-core/src/game_loop.rs` follows the 7.72 server's
`AdvanceGame`. Each beat it drains client commands (one game packet per connection per
wakeup, as `ReceiveData` does), runs due creature ToDo actions, advances monster AI,
conditions, decay and spawns, then flushes the outgoing packets.

## Client versions

Mechanics are the same for every client version. Two seams keep the versions apart:

| Seam | Crate | Varies |
|------|-------|--------|
| `ProtocolVersion` / `ProtocolCodec` | `tfs-rust-common`, `tfs-rust-net` | Packet layout per client (7.72, 8.0, 10.98) |
| `MechanicsProfile` | `tfs-rust-core` | Features that only exist in later clients, behind version checks |

`clientVersion` in `config.lua` selects the codec. `mechanicsVersion` selects the rules and
the data, and defaults to `clientVersion`; `740` runs 7.4 rules on the 7.72 client: `data/` is the 7.72 base, and
`data/versions/<version>/` holds what a later version changed (scripts, creatures, NPCs and
`item_changes.ron` on top of `data/items/items.ron`). See
[860/DATA_OVERLAYS.md](860/DATA_OVERLAYS.md).

## Content and scripts

- `tfs-rust-content` loads the item catalogs, the OTBM map, houses, spawns, monsters,
  NPCs and vocations at startup.
- `tfs-rust-lua` embeds LuaJIT through `mlua` and implements the TFS script API.
  A script for an item, a spell or a rune goes before the Rust rule for it. Event scripts
  run beside the Rust code. The world is lent to Lua through scoped borrows,
  so the bridge needs no `unsafe`.
- `data/` is the data pack. Rust knows how the 7.72 rules work and reads their numbers from it at the start
  (`data/formulas/`, `data/defs/`, the [spell files](SPELLS.md)). See `data/scripts/README.md` for how its
  scripts register and [OWN_CONTENT.md](OWN_CONTENT.md) for changing it.

## Persistence

Players are saved on logout and on server save, as on the 7.72 server. Saves go
through an ordered queue on the I/O runtime into MariaDB. Changed map tiles outside
houses are kept in `data/world/forgotten-live.bin` (with `persistMapItems` on) and
restored on boot. That file is runtime state, not tracked in git; each save keeps the
previous one as `.bak`, and an unreadable one is moved aside at boot. Schema
changes are SQLx migrations in `crates/tfs-rust-db/migrations`.

## Parity

`crates/tfs-rust-parity` runs the same scenario on the 7.72 decompile and on this
server, writes both traces in one format, and reports the first difference. The
decompile traces are committed under `golden/`, so CI checks every scenario without
the decompile. See [the parity lab README](../crates/tfs-rust-parity/README.md).
