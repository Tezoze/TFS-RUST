# Analytics dashboard

`tfs-dashboard` is a separate program that shows what the game server's analytics writer
stores in the `an_*` tables. It reads the database only, so it cannot slow or crash the
game server. It never bans, kicks or changes game data.

## Run it

```sh
DATABASE_URL='mysql://user:password@127.0.0.1/forgottenserver' \
TFS_DASH_PASSWORD='at-least-8-characters' \
TFS_DASH_UTC_OFFSET_MINUTES=660 \
cargo run --release -p tfs-dashboard
```

Then open `http://127.0.0.1:8088` and sign in with any user name and that password.

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | The game database. Percent-encode special characters in the password. |
| `TFS_DASH_PASSWORD` | required | Sign-in password, at least 8 characters. |
| `TFS_DASH_ADDR` | `127.0.0.1:8088` | Where it listens. |
| `TFS_DASH_UTC_OFFSET_MINUTES` | `0` | Time zone for "today" and per-day tables (660 = UTC+11). Clock times on the pages follow the browser. |
| `TFS_DASH_ALERT_WEBHOOK` | unset | Discord webhook URL. When set, every alert is also posted there. Treat it as a secret; it is never logged. |
| `TFS_DASH_HEALTH_RETENTION_DAYS` | `30` | Health samples, failed logins and per-minute client activity older than this are deleted hourly. `0` keeps everything. The game server deletes old rows too (`analyticsRetentionDays` in `config.lua`), so the shorter of the two applies. |
| `TFS_DASH_MAP_DIR` | not set | Folder of map pictures from `tfs-map-render`, drawn under the heat map on the World page. Without it the heat map has a plain background. |

Sign-in is HTTP Basic, which is readable on plain HTTP. Keep the default localhost
address and reach it through an SSH tunnel or a reverse proxy with TLS.

The database user needs `SELECT` on the game database, `DELETE` on `an_health_samples`,
`an_login_failures`, `an_player_activity` and `an_kill_census`, `INSERT` on
`an_kill_census` and `an_alerts`,
and `INSERT` and `DELETE` on `an_gold_census` and `an_item_census` (the daily count the
dashboard takes itself, so the game thread never has to count items). Login history, the
5-minute online samples and the gamemaster command log are never deleted.

## The map under the heat map

`tfs-map-render` (in `tools/map-render`) reads the map file and the item list and writes
one small minimap-style picture per floor, one pixel per tile. It needs no database and
no client files, and takes a few seconds:

```sh
cargo run --release -p tfs-map-render -- data /srv/tfs-dashboard/maps
TFS_DASH_MAP_DIR=/srv/tfs-dashboard/maps tfs-dashboard
```

The third argument is the map name (default `forgotten`, for `data/world/forgotten.otbm`).
Run it again after the map changes and restart the dashboard. Colours come from each
tile's ground and blocking items by name (grass, water, sand, walls, trees, stairs), so
they are close to the client's minimap, not identical.

## Pages

- **Overview**: online now, today's peak, logins today, worst tick lateness, events dropped.
- **Population**: players online over time, session lengths, logins per day and hour,
  active characters by vocation and level.
- **World**: monsters killed and characters killed per creature (from hourly snapshots
  of the game's `kill_statistics`), character deaths and player kills (from
  `player_deaths`), and a map of where characters spend their time, per floor.
- **Progress**: experience from kills over time, and the characters with the most
  experience, the best rate per hunting hour and the most levels gained.
- **Economy**: gold held and banked, gold through NPCs, gold rolled into monster loot,
  the gold ledger (flags growth that loot cannot explain), richest characters.
- **Items**: count of every item type in saved inventories and depots, taken once a day,
  with the biggest changes since the previous count.
- **Trades**: player trades, and which accounts hand the most to which.
- **Alerts**: what the dashboard raised and whether the webhook took it. Every 5 minutes
  it checks for late ticks (99th percentile at or above one tick), a silent server,
  dropped analytics events, a burst of failed logins, an account reaching 50 points on
  the Suspects page, and gold growth that loot cannot explain. The same alert is not
  repeated while it cools down (1 to 24 hours by kind). An alert is only a message.
- **Suspects**: accounts ranked by a score built from the recorded signals (hotkey use on
  a client without hotkeys, a login after many failed tries, very busy or round-the-clock
  clients, machine-even item use or spell timing, one-way gold, trades between accounts on one address, long sessions, many
  refused requests). Each line shows its numbers; the rules and thresholds are in
  `src/detect.rs`. It is a reading order only.
- **Security**: failed logins over time and by address and account, addresses used by
  more than one account, accounts seen on many addresses.
- **Client activity**: packets per minute, refused requests, hotkey item uses on a
  client without hotkeys, and how evenly item uses and spells are spaced (a macro is far
  more even than a hand), per character.
- **GM log**: every command a character with gamemaster access ran.
- **Server health**: tick lateness and duration, command queue, Lua time, traffic.
- **Logins**: login and logout history with IP; filter by character, IP or `account:<id>`.

The game server fills the tables when `analyticsEnabled = true` in `config.lua`
(see `crates/tfs-rust-core/src/analytics/`).

Nothing here bans, kicks or changes a character. The pages show numbers for a person to
judge.

Posting to a webhook is an outbound HTTPS request from the dashboard host, so that host
needs CA certificates installed (`ca-certificates` on Debian and Ubuntu).
