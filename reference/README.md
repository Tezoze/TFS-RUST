# Local reference trees

This folder is **gitignored** except for this file. It holds the source trees the
project is checked against. None of it is needed to build, test or run the server.

## Layout

```
reference/
├── cipsoft-772/                 # 7.72 reference stack
│   ├── tibia-game-master/       # Game server decompile: mechanics authority
│   ├── tibia-login/             # Login server
│   ├── tibia-querymanager/      # Account / character database service
│   └── runtime/                 # Game data (dat/objects.srv, map/, …)
├── tvp-772/gameserver/          # TVP 7.72 server: wire cross-check only
├── 800src/                      # 8.0 server source: 8.0 wire
├── 860src/                      # TFS 1.8 downgrade, protocol 8.60
├── 860client/                   # Real CipSoft 8.60 client (Tibia.exe, Tibia.dat): 8.60 wire authority
├── 1098src/                     # TFS 1.4.2 C++: 10.98 wire
└── archives/                    # Original tarballs and binaries
```

`classic-772/` is accepted as an alias for `cipsoft-772/`.

## What each tree is for

| Tree | Authority for |
|------|---------------|
| `cipsoft-772/tibia-game-master/src/` | 7.72 mechanics: AI, pathing, combat, items, NPCs, packets |
| `archives/…/bin/game` | The original binary; it settles disputes with the decompile |
| `tvp-772/gameserver/src/` | Cross-check of 7.72 wire bytes |
| `800src/` | 8.0 wire only. Mechanics stay the 7.72 corpus. |
| `860client/` | 8.60 wire bytes, from reverse engineering ([docs/860](../docs/860/README.md)). |
| `860src/` | 8.60 server layout as a draft only; check bytes against `860client/`. Its mechanics are not 8.60. |
| `1098src/` | 10.98 wire only. Mechanics stay the 7.72 corpus. |

## Tools that read it

Some offline tools and tests look here and skip when the tree is missing:

- `cargo run -p tfs-rust-content --bin patch-otb-waypoints` reads `objects.srv`
  (or `TFS_OBJECTS_SRV`).
- `cargo run --release -p tfs-rust-content --bin convert-sector-map` turns CipSoft sector
  maps into OTBM: the 7.5 map in `runtime/map.bak`, cleaned of player litter by comparing
  it with `runtime/origmap`.
- The parity lab oracle (`crates/tfs-rust-parity`) is built from
  `cipsoft-772/tibia-game-master`. CI uses the committed golden traces instead.

Set `TFS_REFERENCE_DIR` to use a tree outside the repository.
