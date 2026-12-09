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

`clientVersion` selects the protocol: `772` (default) or `800`. Every other key is
documented in `config.lua.dist`.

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
| `database connect` fails | Check MariaDB is running and the credentials, or set `DATABASE_URL`. |
| LuaJIT fails to compile | Install a C compiler and `make` (MSVC tools on Windows). |
| Port 7171 or 7172 in use | Stop the other server: `ss -tlnp \| grep -E '7171\|7172'`. |
| Client times out after login | Set `ip` in `config.lua` (or `TFS_PUBLIC_IP`) to an address the client can reach. Under WSL, Windows and Linux `127.0.0.1` differ. |
