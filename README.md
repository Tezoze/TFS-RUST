# TFS Rust

[![CI](https://github.com/Tezoze/TFS-RUST/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Tezoze/TFS-RUST/actions/workflows/ci.yml)
[![Docker](https://github.com/Tezoze/TFS-RUST/actions/workflows/docker.yml/badge.svg?branch=main)](https://github.com/Tezoze/TFS-RUST/actions/workflows/docker.yml)
[![License: GPL v2](https://img.shields.io/badge/license-GPL--2.0-blue.svg)](LICENSE)
![Rust 1.100.1](https://img.shields.io/badge/rust-1.100.1-orange.svg)

A Tibia game server written in Rust, descended from The Forgotten Server. Its goal is to
behave exactly like the classic **7.72** server: game mechanics are ported from the
CipSoft server decompile, 7.72 packets are byte-exact, and the TFS `data/` Lua pack
loads on top of the native core.

Other client versions share the same mechanics and differ only in their network protocol.

| Client | Status |
|--------|--------|
| **7.72** | Playable since 1.0.0. |
| **8.0** | Playable since 2.0.0, on the same mechanics. |
| **8.60** | Playable since 2.0.0, with its own spells, monsters and NPCs. |
| **10.98** | Playable since 2.0.0, built on 8.60, with the Market, the Store and mounts. The newest and least tested one. |

## Highlights

- **Decompile parity.** Walking, pathing, monster AI, combat, spells, runes, items,
  NPCs, houses, death and logout follow the 7.72 decompile. Ported code cites the C++
  file and function it comes from.
- **Differential parity lab.** More than 1,600 scenarios run on both the decompile and this server
  and must produce the same trace. They run in CI on every pull request
  ([crates/tfs-rust-parity](crates/tfs-rust-parity/README.md)).
- **Single-threaded simulation.** Tokio handles sockets and the database. All world
  state lives on one game thread in `slotmap` storage, fed through channels, so the
  simulation is deterministic and needs no locks.
- **Lua scripting.** A LuaJIT bridge exposes the TFS script API. A script goes
  before the built-in rule for its item, spell or rune. The workspace forbids `unsafe` code.
- **MariaDB via SQLx.** Queries are checked at compile time against a committed
  offline cache, so building needs no database.

## Setting up a server

[docs/SETUP.md](docs/SETUP.md) goes through all of it: the Windows package, Docker or a build of your
own, the database, the config, accounts and characters, clients, backups and updates.

## Quick start with Docker

```bash
git clone https://github.com/Tezoze/TFS-RUST.git
cd TFS-RUST
docker compose up -d
```

This starts MariaDB and the server from the published image
(`ghcr.io/tezoze/tfs-rust`). Use `docker compose up --build` to compile it yourself.

Connect a 7.72 client to `127.0.0.1`, login port **7171**, with account **1** and
password **1**. The characters God, Master Sorcerer, Elder Druid, Royal Paladin and
Elite Knight are ready to play. See [docs/DOCKER.md](docs/DOCKER.md) for settings and
LAN play.

## Windows

Download `TFS-RUST-<version>-windows-x64.zip` from the
[releases](https://github.com/Tezoze/TFS-RUST/releases), unpack it and follow its `README.txt`. Besides the zip you
need MariaDB.

## Building from source

You need Rust (the pinned toolchain installs itself through rustup), a C compiler for
the vendored LuaJIT, and MariaDB or MySQL to run the server.

```bash
SQLX_OFFLINE=true cargo build --release --bin tfs-rust
cp config.lua.dist config.lua      # set your database credentials
./target/release/tfs-rust
```

The server listens on 7171 (login) and 7172 (game). [docs/COMPILING.md](docs/COMPILING.md)
has the details for Linux, macOS and Windows. To build your own server on a client version,
see [docs/OWN_CONTENT.md](docs/OWN_CONTENT.md); for its spells,
[docs/SPELLS.md](docs/SPELLS.md).

## Project layout

| Path | Contents |
|------|----------|
| `rust-src/main.rs` | The `tfs-rust` binary |
| `crates/tfs-rust-core` | Game world, creatures, AI, movement, combat, game loop |
| `crates/tfs-rust-net` | Login and game servers, RSA/XTEA, per-version packet codecs |
| `crates/tfs-rust-content` | OTB, OTBM, item catalogs, monsters, NPCs, vocations |
| `crates/tfs-rust-lua` | LuaJIT bridge implementing the TFS script API |
| `crates/tfs-rust-db` | MariaDB access and migrations |
| `crates/tfs-rust-common` | Shared ids, positions, opcodes and protocol versions |
| `crates/tfs-rust-parity` | Differential parity lab against the 7.72 decompile |
| `tools/loadgen` | Headless bot load generator |
| `tools/packet-proxy` | Packet capture proxy for protocol work |
| `tools/dashboard` | Operator dashboard for the analytics tables ([README](tools/dashboard/README.md)) |
| `data/` | Data pack: Lua scripts, monsters, NPCs, items, world map |
| `lua-defs/` | LuaLS type stubs for script authors |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the pieces fit together.

## Contributing

Bug reports and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md)
first: behaviour changes have to match the 7.72 decompile and come with a parity
scenario. Release notes are in [CHANGELOG.md](CHANGELOG.md).

## License

GPL-2.0, like The Forgotten Server it descends from. See [LICENSE](LICENSE) and
[AUTHORS](AUTHORS). Tibia is a trademark of CipSoft GmbH; this project is not affiliated
with or endorsed by CipSoft.
