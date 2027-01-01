# Running with Docker

`docker-compose.yml` runs three services:

| Service | Role |
|---------|------|
| `db` | MariaDB 11. Data is kept in the `tfs-mariadb` volume. |
| `tfs` | The game server. The schema is created by its migrations on first start. |
| `seed` | One-shot job that adds the development account once the schema exists. |

## Start

```bash
git clone https://github.com/Tezoze/TFS-RUST.git
cd TFS-RUST
docker compose up -d
```

Compose pulls `ghcr.io/tezoze/tfs-rust:latest`, which is published from every push to
`main`. To compile the image from your checkout instead:

```bash
docker compose up -d --build
```

Stop any server already running on the host first: both use ports 7171 and 7172.

## Connect

Use a 7.72 client with server `127.0.0.1`, port **7171**, account **1**, password **1**.

| Character | |
|-----------|--|
| God | Gamemaster (group 6) |
| Master Sorcerer, Elder Druid, Royal Paladin, Elite Knight | Level 100 |

The seed is idempotent and leaves existing rows alone. Its SQL is
`docker/seed_dev_account.sql`. For accounts of your own, see
[SETUP.md](SETUP.md#accounts-and-characters).

### Clients on another machine

The server tells clients where to connect after login. Set `TFS_PUBLIC_IP` in `.env`
to the host's LAN or public address (not the container's).

## Settings

Copy `.env.example` to `.env` to change any of these:

| Variable | Default | Effect |
|----------|---------|--------|
| `TFS_IMAGE` | `ghcr.io/tezoze/tfs-rust:latest` | Image to run. Forks set their own. |
| `TFS_PUBLIC_IP` | `127.0.0.1` | Address clients use for the game server |
| `MYSQL_PASSWORD` | `forgottenserver` | Server's database password |
| `MYSQL_ROOT_PASSWORD` | `forgottenserver` | MariaDB root password |
| `RUST_LOG` | `info` (`tfs_obs` off) | Log filter |

To use your own config or data pack without rebuilding, uncomment the two lines under
`volumes` of the `tfs` service in `docker-compose.yml`:

```yaml
volumes:
  - tfs-state:/srv/state
  - ./config.lua:/srv/config.lua:ro
  - ./data:/srv/data:ro
```

[OWN_CONTENT.md](OWN_CONTENT.md) explains what you can change in them.

The `tfs-state` volume holds the live map file (`persistMapItems = true`), so items on
the ground survive a new container, and the copies of the database. The image points
`TFS_LIVE_MAP_DIR` and `TFS_BACKUP_DIR` at it; without them the file sits beside the map in
the data pack and the copies go to `backupFolder`.

MariaDB is not published on the host, so it cannot clash with a local database. To
reach it from a host binary, add `ports: ["3306:3306"]` to the `db` service.

## Logs and shutdown

```bash
docker compose logs -f tfs      # server log
docker compose down             # stop; the database volume is kept
docker compose down -v          # stop and delete the database
```

Stopping the container sends SIGINT, which logs everyone out, saves and exits. Compose
waits up to 3 minutes (`stop_grace_period`) for that save. With plain `docker run`, pass
`--stop-timeout 180`: Docker's default of 10 seconds can kill the server before the save
commits, and everyone online then rolls back to their last save.

## Backups

The server copies its database every 6 hours and before an update changes it
([SETUP.md](SETUP.md#backups) has the details). The copies are in the `tfs-state`
volume, which `docker compose down -v` deletes together with the database. Take them out of it
from time to time:

```bash
docker compose exec tfs tfs-rust --backup                  # make one now
docker compose cp tfs:/srv/state/backups/. ./backups       # all of them, to ./backups here
```

To put one back, stop the server, empty the database, restore, and start again. The second
command deletes everything that is in the database now:

```bash
docker compose stop tfs
docker compose exec db sh -c 'mariadb -uroot -p"$MARIADB_ROOT_PASSWORD" -e "DROP DATABASE forgottenserver; CREATE DATABASE forgottenserver"'
docker compose run --rm tfs --restore /srv/state/backups/forgottenserver_2026-12-28_04-30-00.sql.gz
docker compose start tfs
```

## The image

The `Dockerfile` has two stages:

1. `rust:1.100.1-bookworm` builds the release binary with `--locked` and
   `SQLX_OFFLINE=true`.
2. `debian:bookworm-slim` runs it as the unprivileged user `tfs`, with `config.lua.dist`
   as `/srv/config.lua`, `key.pem`, `data/` and the migrations.

`docker/entrypoint.sh` waits for the database port, then starts the server.

## Not for production as-is

The default passwords, the public `key.pem` and account 1/1 are for local play. Change
them before exposing a server to the internet. The Compose file also runs
`docker/seed_dev_account.sql` on every start, so remove the `seed` service as well. The
full list is in [SETUP.md](SETUP.md#opening-the-server-to-the-public).
