# Compiling and running

This guide builds the `tfs-rust` server from source and runs it against a local MariaDB.
To run it in containers instead, see [DOCKER.md](DOCKER.md).

## Requirements

| Tool | Why |
|------|-----|
| [rustup](https://rustup.rs/) | The toolchain is pinned in `rust-toolchain.toml` (Rust 1.100.1). rustup installs it, with `rustfmt` and `clippy`, on the first `cargo` command. |
| C compiler and `make` | `mlua` builds a vendored LuaJIT. |
| Git | To clone the repository. |
| MariaDB 10.6+ or MySQL 8 | Only to run the server. Building does not need a database. |

### Linux

```bash
# Debian / Ubuntu
sudo apt install build-essential git pkg-config mariadb-server
# Fedora
sudo dnf install gcc gcc-c++ make git mariadb-server
# Arch
sudo pacman -S base-devel git mariadb
```

### macOS

```bash
xcode-select --install
brew install mariadb
```

### Windows

Install rustup with the MSVC toolchain, the Visual Studio Build Tools (C++ workload)
and MariaDB. Build from a Developer PowerShell so `cl.exe` is on `PATH`.

To only run a server, take the zip of the
[latest release](https://github.com/Tezoze/TFS-RUST/releases) instead: nothing needs to be built.

## Build

```bash
git clone https://github.com/Tezoze/TFS-RUST.git
cd TFS-RUST
SQLX_OFFLINE=true cargo build --release --bin tfs-rust
```

The binary is `target/release/tfs-rust`. The first build takes a few minutes because
LuaJIT and the dependency tree compile from source.

`SQLX_OFFLINE=true` makes SQLx check queries against the committed `.sqlx/` cache
instead of a live database. Set it in your shell profile if you build often.

## Set up the database

Create an empty database and a user for the server:

```sql
CREATE DATABASE forgottenserver CHARACTER SET utf8mb4;
CREATE USER 'forgottenserver'@'localhost' IDENTIFIED BY 'change-me';
GRANT ALL PRIVILEGES ON forgottenserver.* TO 'forgottenserver'@'localhost';
```

The server creates and upgrades the schema itself: it runs the migrations in
`crates/tfs-rust-db/migrations` on every start. An existing TFS 1.x database is detected
and upgraded in place.

`schema.sql` in the repository root is the TFS baseline and is optional. If you import
it first, the server adopts it and runs the later migrations on top.

### One database per server

A running server locks its database. A second one waits 15 seconds, in case the first is just
stopping, and then ends without having changed anything. Two worlds need two databases, also
when they run from one checkout.

A database belongs to its map and rules. Started with another `mapName`, `clientVersion` or
`mechanicsVersion`, or without items you added yourself, the server may find saved house items
it has no place for. The next house save would delete them, so it does not start and lists the
houses and item types instead. Nothing is written before that check, apart from migrations.
Correct the config and start again.

To lose those items on purpose, copy the database (`tfs-rust --backup`) and start once with
`TFS_ACCEPT_HOUSE_LOSS` set to the number in the message. Another number is not accepted, so a
value left behind does not cover a later mistake. In Docker, a refused server restarts and is
refused again until you act: see `docker compose logs tfs`.

Things on characters are kept, contents of unknown bags included, with a warning in the log.

## Configure

```bash
cp config.lua.dist config.lua
```

Set the database keys in `config.lua` (the file is gitignored):

```lua
mysqlHost = "127.0.0.1"
mysqlUser = "forgottenserver"
mysqlPass = "change-me"
mysqlDatabase = "forgottenserver"
mysqlPort = 3306
```

`clientVersion` selects the protocol: `772` (in the template), `800`, `860` or `1098`.
`mechanicsVersion` selects the rules when they differ from the client (`740` on `772`). Every key
is documented in `config.lua.dist`.

The server does not start when a key has a value it cannot use, such as an unknown `worldType` or
`serverSaveTime`, and says which one. It warns about a key that looks misspelled and about old keys
that do nothing. `tfs-rust --check-data` shows the same without a start.

To change scripts, monsters, items and rules, edit `data/`: [OWN_CONTENT.md](OWN_CONTENT.md).

Environment variables override the config file:

| Variable | Effect |
|----------|--------|
| `DATABASE_URL` | Database URL; overrides the `mysql*` keys |
| `TFS_CONFIG` | Config file path (default `config.lua`) |
| `TFS_DATA_DIR` | Data pack directory (default `data`) |
| `TFS_MAP_OTBM` | Map file under the data directory; overrides `mapName` |
| `TFS_RSA_PEM` | RSA private key (default `key.pem`) |
| `TFS_LOGIN_ADDR`, `TFS_GAME_ADDR` | Bind addresses |
| `TFS_PUBLIC_IP`, `TFS_GAME_PORT` | Game server address sent to clients after login |
| `TFS_SERVER_NAME`, `TFS_MOTD` | Override `serverName` and `motd` |
| `TFS_MIGRATIONS_DIR` | Migrations directory |
| `TFS_BACKUP_DIR` | Folder for the copies of the database; overrides `backupFolder` |
| `TFS_ACCEPT_HOUSE_LOSS` | Start although that many house items are lost ([above](#one-database-per-server)) |
| `TFS_IO_WORKER_THREADS` | Tokio I/O workers (default 2) |
| `RUST_LOG` | Log filter, e.g. `info,tfs_rust_core=debug` |

## Run

Run the server from the repository root, so `data/` and `key.pem` resolve:

```bash
./target/release/tfs-rust
```

It listens on **7171** (login) and **7172** (game). Point a 7.72 client at the `ip` in
`config.lua`. Use `127.0.0.1` rather than `localhost` when the server binds IPv4 only.

To create a test account, load the development seed once the server has started:

```bash
mysql -u forgottenserver -p forgottenserver < docker/seed_dev_account.sql
```

That adds account `1`, password `1`, with a God character and one level 100 character
per vocation.

### The daily save stops the server

With `serverSaveShutdown = true` (the default, like the 7.72 daily reboot) the server
saves and exits at `serverSaveTime` (`"4:30"`, `"04:30"` or `"04:30:00"`). Docker Compose restarts it. When you run the binary
yourself, run it under something that starts it again, for example a systemd unit:

```ini
[Service]
WorkingDirectory=/srv/tfs-rust
ExecStart=/srv/tfs-rust/target/release/tfs-rust
Restart=always
RestartSec=5
KillSignal=SIGINT
TimeoutStopSec=180
```

`KillSignal=SIGINT` makes a stop save everyone first; keep `TimeoutStopSec` above
`shutdownSaveTimeout`. Set `serverSaveShutdown = false` to save without exiting.

## Backups

The server copies its database every 6 hours, and before an update of the server changes it.
The copies are compressed SQL files in `backups/`, such as
`forgottenserver_2026-12-28_04-30-00.sql.gz`. The newest 8 stay, and the last one of each of 30
days; the `backup*` keys in `config.lua` change all of this. The game does not wait for a copy
and no table is locked.

It uses `mariadb-dump` or `mysqldump`, which must be on the `PATH`. They come with the database's
client programs, such as `mariadb-client` on Debian and Ubuntu. A copy that fails is an error in
the log, `THE DATABASE WAS NOT COPIED` with the reason, and the server goes on without it. Look
once after the first start that a file is there.

```bash
tfs-rust --backup            # make a copy now, also while the server runs
tfs-rust --restore <file>    # put a copy back
```

`--restore` only writes into an empty database. The safest way is a new one: create it, put its
name into `mysqlDatabase`, restore, and start the server. The old one stays as it is until you
delete it. A copy of an older server is updated by the next start.

What a copy does not have:

- What characters online did since their last save. They are saved at logout, at the daily save
  and when the server stops.
- Items on the ground (`persistMapItems`), which are in a file beside the map.
- Procedures and events that you added to the database by hand. Triggers and views are in it, and
  belong to the user who puts them back.
- Protection from a broken disk, as long as `backupFolder` is on the same one. Copy the files
  to another computer too. They hold the password hashes of all accounts, so keep them private.

## Before opening the server to the public

- Do not load `docker/seed_dev_account.sql`, or delete account `1` afterwards: it is a
  God account with the password `1`.
- Give the database user a real password and keep port 3306 closed to the internet.
- Generate your own `key.pem` if your players use a client patched with your key.
- Set `ip` to the address clients reach, and review `rateExp`, `rateSkill`, `rateLoot`
  `rateMagic` and `rateSpawn`: 7.72 is 1 for all five, and `config.lua.dist` ships
  `rateExp` 5 and `rateMagic` 3.
- Leave `onePlayerOnlinePerAccount = true` unless you want several characters of one
  account online together.
- Analytics rows are deleted after `analyticsRetentionDays` and
  `analyticsHistoryRetentionDays`; the dashboard in `tools/dashboard` is optional.
- Check that `backups/` fills, and keep copies on another computer too ([Backups](#backups)).
- Run the server under a supervisor (see above) so it comes back after the daily save.

## Test

These are the checks CI runs on every pull request:

```bash
cargo fmt --all -- --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets --locked -- -D warnings
SQLX_OFFLINE=true cargo test --workspace --locked
```

The test run includes the parity lab's golden replay. See
[crates/tfs-rust-parity](../crates/tfs-rust-parity/README.md) to run single scenarios.

## Changing SQL queries

After editing a `query!` macro or a migration, refresh the offline cache against a
database that has the current schema, and commit the result:

```bash
cargo install sqlx-cli --no-default-features --features mysql,rustls
export DATABASE_URL='mysql://forgottenserver:change-me@127.0.0.1:3306/forgottenserver'
cargo sqlx prepare --workspace -- --workspace
```

## Troubleshooting

| Problem | Fix |
|---------|-----|
| `cannot read RSA PEM` | Run from the repository root or set `TFS_RSA_PEM`. |
| A script, monster or map does not load | `tfs-rust --check-data` reads all content without a database and prints what is wrong. |
| `database connect` fails | Check MariaDB is running and the credentials, or set `DATABASE_URL`. |
| `THE DATABASE WAS NOT COPIED` | The message says why. Usually `mariadb-dump` is not installed ([Backups](#backups)). |
| LuaJIT fails to compile | Install a C compiler and `make` (MSVC tools on Windows). |
| `config.lua: ... must be` or `is ...: write` | A key has a value the server cannot use. The message names the keys and what may stand there. |
| Port 7171 or 7172 in use | Stop the other server: `ss -tlnp \| grep -E '7171\|7172'`. |
| Client times out after login | Set `ip` in `config.lua` (or `TFS_PUBLIC_IP`) to an address the client can reach. Under WSL, Windows and Linux `127.0.0.1` differ. |
