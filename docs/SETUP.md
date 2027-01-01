# Setting up a server

From nothing to a running server with accounts of your own. Three ways lead there:

| Way | For |
|-----|-----|
| [Windows package](#windows) | Windows. Nothing to compile. |
| [Docker](#docker) | The quickest start on Linux and macOS. The database comes with it. |
| [From source](#linux-from-source) | A Linux server you run for long, or your own changes to the code. |

Then: [configure](#configure), [start and stop](#start-and-stop), [connect a client](#connect-a-client),
[make accounts](#accounts-and-characters), and before others join,
[open it to the public](#opening-the-server-to-the-public).

An empty server with the default map needs about 1 GB of memory; plan for 2 GB.

## Windows

You need 64-bit Windows 10 or 11, or Server 2016 and later.

1. Install [MariaDB](https://mariadb.org/download) 10.6 or later. The installer asks for a password
   for the user `root`.
2. Download `TFS-RUST-<version>-windows-x64.zip` from the
   [releases](https://github.com/Tezoze/TFS-RUST/releases) and unpack it. The program is not signed,
   so Windows may warn at the first start.
3. Open "Command Prompt (MariaDB)" from the Start menu, run `mariadb -u root -p` and
   [create the database](#create-the-database).
4. Double-click `start-server.bat`. The first time it only makes `config.lua`.
   [Configure](#configure) it.
5. Double-click `start-server.bat` again. The server is ready when it says
   `Forgotten is now online!`, with your `serverName`.

`start-server.bat` also starts the server again after the daily save. In this guide, read
`tfs-rust` as `tfs-rust.exe` and `mysql` as `mariadb`.

## Docker

```bash
git clone https://github.com/Tezoze/TFS-RUST.git
cd TFS-RUST
docker compose up -d
```

This starts the database, the server and a [test account](#a-test-account). Settings, backups and
updates differ a little in containers: [DOCKER.md](DOCKER.md) has them. The rest of this guide is for
a server without containers, except for [connecting a client](#connect-a-client) and
[accounts](#accounts-and-characters). To enter SQL there:

```bash
docker compose exec db sh -c 'mariadb -uroot -p"$MARIADB_ROOT_PASSWORD" forgottenserver'
```

## Linux, from source

1. Install the tools and the database. On Debian and Ubuntu:

   ```bash
   sudo apt install build-essential git pkg-config mariadb-server
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

   Open a new shell afterwards. [COMPILING.md](COMPILING.md#requirements) has the packages of other
   systems.
2. Build. The first time takes several minutes.

   ```bash
   git clone https://github.com/Tezoze/TFS-RUST.git
   cd TFS-RUST
   SQLX_OFFLINE=true cargo build --release --locked --bin tfs-rust
   ```

   To run a release instead of the newest state, add `git checkout v2.0.0` before the build.
3. Run `sudo mariadb` and [create the database](#create-the-database).
4. Copy the config and [fill it in](#configure):

   ```bash
   cp config.lua.dist config.lua
   ```

5. Start it in this folder, where `data/` and `key.pem` are:

   ```bash
   ./target/release/tfs-rust
   ```

   It is ready when it says `Forgotten is now online!`, with your `serverName`.

## Create the database

With a password of your own in place of `change-me`:

```sql
CREATE DATABASE forgottenserver CHARACTER SET utf8mb4;
CREATE USER 'forgottenserver'@'localhost' IDENTIFIED BY 'change-me';
GRANT ALL PRIVILEGES ON forgottenserver.* TO 'forgottenserver'@'localhost';
```

Leave it empty. The server makes its tables at the first start and updates them after that. It also
takes the database of a TFS 1.x server and updates it in place; [copy it](#backups) before you try.

### One database per server

A running server locks its database. A second one waits 15 seconds, in case the first is just
stopping, and then ends without having changed anything. Two worlds need two databases, also
when they run from one folder.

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

`config.lua` explains each of its keys. These are the ones to look at first:

| Key | What to enter |
|-----|---------------|
| `mysqlPass` | The password of the database user. The other `mysql*` keys fit the names above. |
| `clientVersion` | The client of your players: `772`, `800`, `860` or `1098`. Choose before the first character exists. |
| `mechanicsVersion` | `740` for 7.4 rules on the 7.72 client, a [work in progress](740.md). Leave it out otherwise. |
| `ip` | The address that players reach the server at. `127.0.0.1` is for this computer only. |
| `serverName`, `motd` | The name of the world, and the message at login. |
| `worldType` | `pvp`, `no-pvp` or `pvp-enforced`. |
| `rateExp`, `rateSkill`, `rateLoot`, `rateMagic`, `rateSpawn` | 1 is the original speed. The template has `rateExp` 5 and `rateMagic` 3. |
| `houseCommands` | `true` for `!buyhouse`, `!leavehouse` and `!sellhouse`. Otherwise houses change hands only by a website's auction or by transfer. |
| `learnSpells` | `false` if players should not have to buy their spells from NPCs. |
| `freePremium` | `true` makes every account premium. |
| `serverSaveTime` | The time of the daily save, after which [the server ends](#the-daily-save-stops-the-server). |

Check it without a start:

```bash
./target/release/tfs-rust --check-data
```

It reads the config, the scripts, the monsters and the map, and says what is wrong. The server does not
start with a value it cannot use, such as an unknown `worldType`, and names the key.

To change scripts, monsters, items, spells and rules, see [OWN_CONTENT.md](OWN_CONTENT.md).

### Environment variables

They win over the config file:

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

## Start and stop

Stop the server with Ctrl+C and wait until it has ended: it logs everyone out and saves first. Killing
it takes everyone online back to their last save.

On Windows, answer Y when it asks whether to terminate the batch job, or the server starts again.
Closing the window saves too, but Windows gives a program only about 5 seconds for it.

### The daily save stops the server

With `serverSaveShutdown = true` (the default, like the daily reboot of 7.72) the server saves and
exits at `serverSaveTime`. Something has to start it again: `start-server.bat` and Docker Compose do.
On Linux use a systemd unit. With `serverSaveShutdown = false` it saves and goes on.

### systemd

Make a user for the server and give it the folder, here `/srv/tfs-rust`:

```bash
sudo useradd --system --home-dir /srv/tfs-rust tfs
sudo chown -R tfs: /srv/tfs-rust
```

Write `/etc/systemd/system/tfs-rust.service`. Where the database's service has another name, such as
`mysql.service`, change that too:

```ini
[Unit]
Description=TFS Rust
Wants=network-online.target
After=network-online.target mariadb.service

[Service]
User=tfs
WorkingDirectory=/srv/tfs-rust
ExecStart=/srv/tfs-rust/target/release/tfs-rust
Restart=always
RestartSec=5
KillSignal=SIGINT
TimeoutStopSec=180

[Install]
WantedBy=multi-user.target
```

`KillSignal=SIGINT` makes a stop save everyone first; keep `TimeoutStopSec` above
`shutdownSaveTimeout`. Then:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now tfs-rust    # now, and after each boot
journalctl -u tfs-rust -f               # the log
sudo systemctl stop tfs-rust            # save and stop
```

## Connect a client

The client needs the version in `clientVersion`, your server's address with port **7171**, and the
usual Open Tibia RSA key, the public half of `key.pem`. With another key the login ends with
"Disconnected from server".

[Patella-Plus](https://github.com/Tezoze/Patella-Plus/releases) plays all versions of this server, on
Windows and Linux. It has the right key since 1.0.1; you add the game's files of your version.

After the login the client connects to the address in `ip`, on port **7172**. A client that lists
the characters and then gets no further usually cannot reach that address.

## Accounts and characters

The server has no account manager. Players get accounts from a website of yours, or from you, in SQL.
A website for TFS 1.x databases knows the tables `accounts` and `players`, but not everything that
this server added to them; try it on a test database first.

Open the database with `mysql -u forgottenserver -p forgottenserver`.

### A test account

To look around, load account `1` with password `1`. Its characters are God, Master Sorcerer, Elder
Druid, Royal Paladin and Elite Knight. Start the server once before, so that the tables exist:

```bash
mysql -u forgottenserver -p forgottenserver < docker/seed_dev_account.sql
```

In the Windows package the file is `test-account.sql`. Docker has loaded it already.

Load it before you make accounts of your own. 7.72 and 8.0 log in with the account's number, which is
only 1 when it is the first one. Otherwise `SELECT id FROM accounts WHERE name = '1';` shows it.

### An account

```sql
INSERT INTO accounts (id, name, password, email, creation)
VALUES (1234567, '1234567', SHA1('a-password'), '', UNIX_TIMESTAMP());
```

The clients 7.72 and 8.0 log in with the **number** in `id`, and 8.60 and 10.98 with the **name**. For
the first two, give both the same number, and keep it secret like a password. At the first login the
server replaces the SHA1 password by a bcrypt hash.

### A character

A knight of level 8 in Thais:

```sql
INSERT INTO players (name, account_id, town_id, vocation, sex, looktype, level, experience, health, healthmax, mana, manamax, cap)
VALUES ('Sir Example', 1234567, 1, 4, 1, 131, 8, 4200, 185, 185, 35, 35, 470);
```

| Column | Values |
|--------|--------|
| `town_id` | The temple where the character starts. 1 is Thais on the default map. |
| `vocation` | 1 sorcerer, 2 druid, 3 paladin, 4 knight |
| `sex` | 0 female, 1 male |
| `looktype` | Female 136 to 139, male 128 to 131: citizen, hunter, mage, knight |

The character gets its first equipment at the first login.

### A gamemaster

Both the account and the character need the right. **Log the character out first**: the server reads
these values at login.

```sql
UPDATE accounts SET type = 6 WHERE id = 1234567;
UPDATE players SET group_id = 6 WHERE name = 'Sir Example';
```

6 is a god with all commands; 4 is a gamemaster in both tables. In `players`, 2 is a tutor, 3 a senior
tutor and 5 a community manager. `data/defs/groups.lua` says what each group may do, and
`data/scripts/talkactions/` has the commands, for example:

| Command | Effect |
|---------|--------|
| `/i 3043, 10` | Makes items, by id or name |
| `/m rat` | Makes a monster |
| `/goto <name>` | Goes to a creature |
| `/t` | Goes to your temple |

## Backups

The server copies its database every 6 hours, and before an update of the server changes it.
The copies are compressed SQL files in `backups/`, such as
`forgottenserver_2026-12-28_04-30-00.sql.gz`. The newest 8 stay, and the last one of each of 30
days; the `backup*` keys in `config.lua` change all of this. The game does not wait for a copy
and no table is locked.

It uses `mariadb-dump` or `mysqldump`, which must be on the `PATH`. They come with the database's
client programs, such as `mariadb-client` on Debian and Ubuntu, and `start-server.bat` finds them by
itself. A copy that fails is an error in the log, `THE DATABASE WAS NOT COPIED` with the reason, and
the server goes on without it. Look once after the first start that a file is there.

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

## Updating

Read the [changelog](../CHANGELOG.md) and make a copy with `tfs-rust --backup`. Stop the server.

- **Windows:** unpack the new version into a new folder. Copy `config.lua`, the folder `backups` and the
  files of `data` that you changed into it.
- **From source:** `git pull`, then build again. Git stops if you changed files of `data` that are new
  too; commit your changes first.
- **Docker:** `docker compose pull`, then `docker compose up -d`.

Compare your `config.lua` with the new `config.lua.dist`, run `tfs-rust --check-data` and start. The
server updates the database itself. An older server may not start with an updated database: to go back,
restore the copy too.

## Opening the server to the public

- Delete the test account, or never load it: it is a god account with the password `1`. Its characters
  go with it.

  ```sql
  DELETE FROM accounts WHERE name = '1';
  ```

  In Docker, remove the `seed` service as well, or it comes back.
- Set `ip` to the address that players reach, and open the ports **7171** and **7172** (TCP) in the
  firewall and the router.
- Give the database user a real password and keep port 3306 closed to the internet.
- The `key.pem` here is known to everyone, and so is every login that is made with it, to someone who
  can listen on the line. With a key of your own (`openssl genrsa -traditional -out key.pem 1024`) your
  players need its public half in their clients. Patella-Plus takes it as `RsaModulus` in `Patella.ini`,
  the number that this prints:

  ```bash
  openssl rsa -in key.pem -noout -modulus | sed 's/Modulus=//' | python3 -c 'print(int(input(), 16))'
  ```
- Review the rates. 7.72 is 1 for all five.
- Leave `onePlayerOnlinePerAccount = true` unless you want several characters of one
  account online together.
- Check that `backups/` fills, and keep copies on another computer too.
- Let something start the server again after the daily save ([above](#the-daily-save-stops-the-server)).
- Analytics rows are deleted after `analyticsRetentionDays` and
  `analyticsHistoryRetentionDays`; the [dashboard](../tools/dashboard/README.md) that shows them is
  optional.

## Troubleshooting

| Problem | Fix |
|---------|-----|
| `database connect` fails | Check that MariaDB runs and that the `mysql*` keys fit, or set `DATABASE_URL`. |
| `cannot read RSA PEM` | Start in the folder with `key.pem`, or set `TFS_RSA_PEM`. |
| `config.lua: ... must be` or `is ...: write` | A key has a value the server cannot use. The message names the keys and what may stand there. |
| A script, monster or map does not load | `tfs-rust --check-data` reads all content without a database and prints what is wrong. |
| The server refuses to start and lists houses | Another map or other rules than the database has ([above](#one-database-per-server)). |
| `THE DATABASE WAS NOT COPIED` | The message says why. Usually `mariadb-dump` is not installed ([Backups](#backups)). |
| Port 7171 or 7172 in use | Another server runs. `ss -tlnp \| grep -E '7171\|7172'` finds it, or `netstat -ano` on Windows. |
| "Disconnected from server" at login | The client has another RSA key, or another version than `clientVersion`. |
| The character list comes, then nothing | Set `ip` (or `TFS_PUBLIC_IP`) to an address the client can reach, and open port 7172. Under WSL, `127.0.0.1` of Windows and Linux differ. |
| A gamemaster's command is only said aloud | The character was online when you changed its group. Log out and change it again. |
