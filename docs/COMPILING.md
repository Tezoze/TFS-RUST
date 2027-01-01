# Compiling

This guide builds the `tfs-rust` server from source, tests it and prepares changes. To set a server
up and run it, with its database, config and accounts, see [SETUP.md](SETUP.md). Nothing needs to be
built for that on Windows ([releases](https://github.com/Tezoze/TFS-RUST/releases)) or with
[Docker](DOCKER.md).

## Requirements

| Tool | Why |
|------|-----|
| [rustup](https://rustup.rs/) | The toolchain is pinned in `rust-toolchain.toml` (Rust 1.100.1). rustup installs it, with `rustfmt` and `clippy`, on the first `cargo` command. |
| C compiler, and `make` outside Windows | `mlua` builds a vendored LuaJIT. |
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

Install [Git](https://git-scm.com/download/win), [rustup](https://rustup.rs/) with the MSVC toolchain
it offers, and the Visual Studio Build Tools with "Desktop development with C++". Any PowerShell will
do: the build finds the compiler by itself.

## Build

```bash
git clone https://github.com/Tezoze/TFS-RUST.git
cd TFS-RUST
SQLX_OFFLINE=true cargo build --release --locked --bin tfs-rust
```

In PowerShell, set the variable first:

```powershell
$env:SQLX_OFFLINE = "true"
cargo build --release --locked --bin tfs-rust
```

The program is `target/release/tfs-rust`, or `target\release\tfs-rust.exe`. The first build takes
several minutes because LuaJIT and the dependencies compile from source.

`SQLX_OFFLINE=true` makes SQLx check queries against the committed `.sqlx/` cache instead of a live
database. Set it in your shell profile if you build often.

For work on the code, leave `--release` out: it builds faster, but the server runs much slower. A
package for other Windows computers is made by `.github/workflows/windows.yml`, which also links the C
runtime into the program.

## Run

The server needs `data/`, `key.pem`, `config.lua` and `crates/tfs-rust-db/migrations`, so start it in
the root of the repository:

```bash
cp config.lua.dist config.lua      # then set the mysql* keys
./target/release/tfs-rust
```

[SETUP.md](SETUP.md) explains [the database](SETUP.md#create-the-database), the
[config](SETUP.md#configure), a [test account](SETUP.md#a-test-account) and
[starting it with the system](SETUP.md#systemd). These two need no database and no client:

```bash
./target/release/tfs-rust --help
./target/release/tfs-rust --check-data    # reads the config and all content, and says what is wrong
```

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
| LuaJIT fails to compile | Install a C compiler and `make` (the C++ build tools on Windows). |
| `link.exe` is not found | Install the C++ build tools of Visual Studio. |
| SQLx wants a `DATABASE_URL` | Set `SQLX_OFFLINE=true`. |
| `query!` finds no cached data | The query is new or changed: [refresh the cache](#changing-sql-queries). |

Problems of a running server are in [SETUP.md](SETUP.md#troubleshooting).
