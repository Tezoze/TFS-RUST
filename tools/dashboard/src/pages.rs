//! The four pages. Each handler runs its queries and returns server-rendered HTML.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

use crate::AppState;
use crate::chart::{LineChart, Series};
use crate::html::{
    escape, format_bytes, format_count, format_duration, format_ip, page, parse_ip, range_links,
    stat_tile, table, time_tag,
};
use crate::queries::{self, LoginFilter};

/// One game tick (beat) in milliseconds. A tick this late was skipped a whole beat.
const TICK_MS: i64 = 50;
const DAY: i64 = 86_400;

pub struct PageError(sqlx::Error);

impl From<sqlx::Error> for PageError {
    fn from(e: sqlx::Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        tracing::error!(error = %self.0, "dashboard query failed");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html(page(
                "Database error",
                "",
                r#"<div class="card">The dashboard could not read the database. The game server is not affected. Details are in the dashboard log.</div>"#,
            )),
        )
            .into_response()
    }
}

pub type PageResult = Result<Html<String>, PageError>;

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Start of the current day in the dashboard's time zone, as unix seconds.
pub fn day_start(now: i64, offset_secs: i64) -> i64 {
    (now + offset_secs).div_euclid(DAY) * DAY - offset_secs
}

#[derive(Deserialize, Default)]
pub struct RangeQuery {
    pub range: Option<String>,
}

/// A page's time range: key, seconds back, and bucket width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub key: &'static str,
    pub secs: i64,
    pub bucket: i64,
}

const HEALTH_RANGES: [Range; 3] = [
    Range {
        key: "1h",
        secs: 3_600,
        bucket: 10,
    },
    Range {
        key: "24h",
        secs: DAY,
        bucket: 300,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: 1_800,
    },
];

const POPULATION_RANGES: [Range; 3] = [
    Range {
        key: "24h",
        secs: DAY,
        bucket: 300,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: 1_800,
    },
    Range {
        key: "30d",
        secs: 30 * DAY,
        bucket: 7_200,
    },
];

/// The range named by `?range=`, or the page's default when missing or unknown.
pub fn pick_range(ranges: &[Range; 3], wanted: Option<&str>, default: usize) -> Range {
    ranges
        .iter()
        .find(|r| Some(r.key) == wanted)
        .copied()
        .unwrap_or(ranges[default])
}

fn vocation_name(id: i64) -> String {
    match id {
        0 => "None".into(),
        1 => "Sorcerer".into(),
        2 => "Druid".into(),
        3 => "Paladin".into(),
        4 => "Knight".into(),
        5 => "Master Sorcerer".into(),
        6 => "Elder Druid".into(),
        7 => "Royal Paladin".into(),
        8 => "Elite Knight".into(),
        other => format!("Vocation {other}"),
    }
}

pub async fn overview(State(state): State<AppState>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let today = day_start(now, state.utc_offset_secs);
    let latest = queries::latest_health(db).await?;
    let peak_today = queries::peak_players_since(db, today).await?;
    let record = queries::record_players(db).await?.max(peak_today);
    let logins = queries::login_totals_since(db, today).await?;
    let health = queries::health_totals_since(db, now - DAY, TICK_MS).await?;

    // A server that stopped reporting is the first thing to see.
    let (online, online_note) = match &latest {
        Some(h) if now - h.time <= 60 => (format_count(h.players), "live".to_string()),
        Some(h) => (
            "–".to_string(),
            format!(
                r#"<span class="warn">no report since</span> {}"#,
                time_tag(h.time)
            ),
        ),
        None => ("–".to_string(), "no data yet".to_string()),
    };
    let late_note = if health.late_windows > 0 {
        format!(
            r#"<span class="warn">{} windows with a tick {TICK_MS} ms or more late</span>"#,
            format_count(health.late_windows)
        )
    } else {
        "no tick a full beat late".to_string()
    };
    let dropped_note = if health.events_dropped > 0 {
        r#"<span class="warn">queue was full</span>"#
    } else {
        "nothing lost"
    };

    let mut body = String::from(r#"<div class="tiles">"#);
    body.push_str(&stat_tile("Online now", &online, &online_note));
    body.push_str(&stat_tile(
        "Peak today",
        &format_count(peak_today),
        &format!("record {}", format_count(record)),
    ));
    body.push_str(&stat_tile(
        "Logins today",
        &format_count(logins.logins),
        &format!(
            "{} characters, {} accounts, {} IPs",
            format_count(logins.characters),
            format_count(logins.accounts),
            format_count(logins.ips)
        ),
    ));
    body.push_str(&stat_tile(
        "Worst tick lateness, 24 h",
        &format!("{} ms", format_count(health.worst_lateness_ms)),
        &late_note,
    ));
    body.push_str(&stat_tile(
        "Analytics events dropped, 24 h",
        &format_count(health.events_dropped),
        dropped_note,
    ));
    body.push_str(&stat_tile(
        "Network, 24 h",
        &format_bytes(health.send_bytes),
        &format!("sent, {} received", format_bytes(health.recv_bytes)),
    ));
    body.push_str("</div>");

    let points = queries::health_series(db, now - DAY, 300).await?;
    let times: Vec<i64> = points.iter().map(|p| p.time).collect();
    body.push_str(r#"<div class="charts">"#);
    body.push_str(
        &LineChart {
            title: "Players online, last 24 hours",
            subtitle: "Highest value in each 5 minutes.",
            unit: "players",
            times: &times,
            series: vec![Series {
                name: "Players",
                values: points.iter().map(|p| p.players).collect(),
            }],
        }
        .render(),
    );
    body.push_str(
        &LineChart {
            title: "Tick lateness, last 24 hours",
            subtitle: "How late game ticks started. A tick is 50 ms.",
            unit: "ms",
            times: &times,
            series: vec![
                Series {
                    name: "99th percentile",
                    values: points.iter().map(|p| p.lateness_p99).collect(),
                },
                Series {
                    name: "Worst",
                    values: points.iter().map(|p| p.lateness_max).collect(),
                },
            ],
        }
        .render(),
    );
    body.push_str("</div>");
    Ok(Html(page("Overview", "/", &body)))
}

pub async fn population(State(state): State<AppState>, Query(q): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&POPULATION_RANGES, q.range.as_deref(), 1);
    let since = now - range.secs;

    let mut body = range_links(
        "/population",
        range.key,
        &[("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")],
    );
    let online = queries::online_series(db, since, range.bucket).await?;
    let times: Vec<i64> = online.iter().map(|(t, _)| *t).collect();
    body.push_str(
        &LineChart {
            title: "Players online",
            subtitle: "From the 5-minute samples, highest value per point.",
            unit: "players",
            times: &times,
            series: vec![Series {
                name: "Players",
                values: online.iter().map(|(_, n)| *n).collect(),
            }],
        }
        .render(),
    );

    let sessions = queries::session_stats_since(db, since).await?;
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Sessions ended",
        &format_count(sessions.sessions),
        "in this range",
    ));
    body.push_str(&stat_tile(
        "Average session",
        &format_duration(sessions.average_secs as i64),
        "",
    ));
    body.push_str(&stat_tile(
        "Longest session",
        &format_duration(sessions.longest_secs),
        &format!("{} of 12 hours or more", format_count(sessions.marathon)),
    ));
    body.push_str("</div>");

    let days = queries::daily_logins(db, now - 30 * DAY, state.utc_offset_secs).await?;
    let rows: Vec<Vec<String>> = days
        .iter()
        .map(|d| {
            vec![
                crate::html::utc_text(d.day_start + state.utc_offset_secs)[..10].to_string(),
                format_count(d.logins),
                format_count(d.accounts),
                format_count(d.characters),
                format_count(d.ips),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Logins per day</h2><p class="sub">Last 30 days, newest first.</p>"#);
    body.push_str(&table(
        &["Day", "Logins", "Accounts", "Characters", "IPs"],
        &rows,
    ));
    body.push_str("</section>");

    let hours = queries::logins_by_hour(db, since, state.utc_offset_secs).await?;
    let rows: Vec<Vec<String>> = hours
        .iter()
        .map(|(h, n)| vec![format!("{h:02}:00"), format_count(*n)])
        .collect();
    body.push_str(r#"<section class="card"><h2>Logins by hour of day</h2><p class="sub">In the dashboard's time zone.</p>"#);
    body.push_str(&table(&["Hour", "Logins"], &rows));
    body.push_str("</section>");

    let vocations = queries::characters_by_vocation(db, since).await?;
    let rows: Vec<Vec<String>> = vocations
        .iter()
        .map(|(v, n)| vec![escape(&vocation_name(*v)), format_count(*n)])
        .collect();
    body.push_str(r#"<section class="card"><h2>Active characters by vocation</h2><p class="sub">Characters that logged in during this range.</p>"#);
    body.push_str(&table(&["Vocation", "Characters"], &rows));
    body.push_str("</section>");

    let bands = queries::characters_by_level_band(db, since).await?;
    let rows: Vec<Vec<String>> = bands
        .iter()
        .map(|(band, n)| {
            let label = match *band {
                0 => "1 to 19".to_string(),
                100 => "100 and up".to_string(),
                b => format!("{b} to {}", b + 19),
            };
            vec![label, format_count(*n)]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Active characters by level</h2><p class="sub">Characters that logged in during this range.</p>"#);
    body.push_str(&table(&["Level", "Characters"], &rows));
    body.push_str("</section>");

    Ok(Html(page("Population", "/population", &body)))
}

pub async fn health(State(state): State<AppState>, Query(q): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&HEALTH_RANGES, q.range.as_deref(), 1);
    let since = now - range.secs;
    let points = queries::health_series(db, since, range.bucket).await?;
    let totals = queries::health_totals_since(db, since, TICK_MS).await?;
    let times: Vec<i64> = points.iter().map(|p| p.time).collect();

    let mut body = range_links(
        "/health",
        range.key,
        &[("1h", "1 hour"), ("24h", "24 hours"), ("7d", "7 days")],
    );
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Worst tick lateness",
        &format!("{} ms", format_count(totals.worst_lateness_ms)),
        &format!(
            "{} of {} windows had a tick {TICK_MS} ms or more late",
            format_count(totals.late_windows),
            format_count(totals.windows)
        ),
    ));
    body.push_str(&stat_tile(
        "Analytics events dropped",
        &format_count(totals.events_dropped),
        "queue full or writer stopped",
    ));
    body.push_str(&stat_tile(
        "Network",
        &format_bytes(totals.send_bytes),
        &format!("sent, {} received", format_bytes(totals.recv_bytes)),
    ));
    body.push_str("</div>");

    body.push_str(r#"<div class="charts">"#);
    let chart = |title, subtitle, unit, series| {
        LineChart {
            title,
            subtitle,
            unit,
            times: &times,
            series,
        }
        .render()
    };
    body.push_str(&chart(
        "Tick lateness",
        "How late game ticks started. A tick is 50 ms. Worst value per point.",
        "ms",
        vec![
            Series {
                name: "99th percentile",
                values: points.iter().map(|p| p.lateness_p99).collect(),
            },
            Series {
                name: "Worst",
                values: points.iter().map(|p| p.lateness_max).collect(),
            },
        ],
    ));
    body.push_str(&chart(
        "Tick duration",
        "Time the game thread spent inside one tick.",
        "ms",
        vec![
            Series {
                name: "99th percentile",
                values: points.iter().map(|p| p.wall_p99).collect(),
            },
            Series {
                name: "Worst",
                values: points.iter().map(|p| p.wall_max).collect(),
            },
        ],
    ));
    body.push_str(&chart(
        "Oldest waiting command",
        "99th percentile age of the oldest client command when the game thread picked it up.",
        "ms",
        vec![Series {
            name: "Command age",
            values: points.iter().map(|p| p.cmd_age_p99).collect(),
        }],
    ));
    body.push_str(&chart(
        "Command queue depth",
        "Most client commands waiting at once.",
        "commands",
        vec![Series {
            name: "Queue depth",
            values: points.iter().map(|p| p.queue_depth).collect(),
        }],
    ));
    body.push_str(&chart(
        "Client commands handled",
        "Total per point.",
        "commands",
        vec![Series {
            name: "Commands",
            values: points.iter().map(|p| p.commands).collect(),
        }],
    ));
    body.push_str(&chart(
        "Lua callback time",
        "99th percentile time of one script callback.",
        "µs",
        vec![Series {
            name: "Lua callback",
            values: points.iter().map(|p| p.lua_us_p99).collect(),
        }],
    ));
    body.push_str(&chart(
        "Network traffic",
        "Bytes received plus sent, total per point.",
        "bytes",
        vec![Series {
            name: "Bytes",
            values: points.iter().map(|p| p.bytes).collect(),
        }],
    ));
    body.push_str(&chart(
        "Players online",
        "Highest value per point.",
        "players",
        vec![Series {
            name: "Players",
            values: points.iter().map(|p| p.players).collect(),
        }],
    ));
    body.push_str(&chart(
        "Analytics events dropped",
        "Events the game thread threw away because the queue was full.",
        "events",
        vec![Series {
            name: "Dropped",
            values: points.iter().map(|p| p.dropped).collect(),
        }],
    ));
    body.push_str("</div>");
    Ok(Html(page("Server health", "/health", &body)))
}

#[derive(Deserialize, Default)]
pub struct LoginsQuery {
    q: Option<String>,
}

/// Read the search box: an IPv4, `account:<id>`, a character name, or nothing.
pub fn parse_login_filter(text: Option<&str>) -> LoginFilter {
    let text = text.unwrap_or("").trim();
    if text.is_empty() {
        return LoginFilter::All;
    }
    if let Some(ip) = parse_ip(text) {
        return LoginFilter::Ip(ip);
    }
    if let Some(id) = text
        .strip_prefix("account:")
        .and_then(|rest| rest.trim().parse().ok())
    {
        return LoginFilter::Account(id);
    }
    LoginFilter::CharacterName(text.to_string())
}

pub async fn logins(State(state): State<AppState>, Query(q): Query<LoginsQuery>) -> PageResult {
    let filter = parse_login_filter(q.q.as_deref());
    let rows = queries::recent_logins(&state.db, &filter, 300).await?;
    let mut body = format!(
        r#"<form class="filter" method="get" action="/logins"><input name="q" value="{}" placeholder="Character name, IP, or account:123" aria-label="Filter"><button>Filter</button></form>"#,
        escape(q.q.as_deref().unwrap_or(""))
    );
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            let ip = format_ip(r.ip);
            let name = r
                .player_name
                .clone()
                .unwrap_or_else(|| format!("#{}", r.player_id));
            vec![
                time_tag(r.time),
                if r.logout { "Logout" } else { "Login" }.to_string(),
                format!(
                    r#"<a href="/logins?q={}">{}</a>"#,
                    escape(&query_encode(&name)),
                    escape(&name)
                ),
                r.level.to_string(),
                format!(r#"<a href="/logins?q=account:{0}">{0}</a>"#, r.account_id),
                format!(r#"<a href="/logins?q={ip}">{ip}</a>"#),
                r.session_secs.map_or_default(format_duration),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Login history</h2><p class="sub">Newest 300 first. Tap a character, account or IP to see only its rows.</p>"#);
    body.push_str(&table(
        &[
            "Time",
            "Event",
            "Character",
            "Level",
            "Account",
            "IP",
            "Session",
        ],
        &cells,
    ));
    body.push_str("</section>");
    Ok(Html(page("Logins", "/logins", &body)))
}

/// Percent-encode a query value (everything but unreserved characters).
pub fn query_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_starts_at_local_midnight() {
        // 2026-12-11 00:45 UTC is 11:45 in UTC+11; that day began at 2026-12-10 13:00 UTC.
        let now = 1_796_949_916;
        assert_eq!(day_start(now, 0), 1_796_947_200);
        assert_eq!(day_start(now, 11 * 3600), 1_796_947_200 - 11 * 3600);
    }

    #[test]
    fn an_unknown_range_falls_back_to_the_page_default() {
        assert_eq!(pick_range(&HEALTH_RANGES, Some("1h"), 1).key, "1h");
        assert_eq!(pick_range(&HEALTH_RANGES, Some("9y"), 1).key, "24h");
        assert_eq!(pick_range(&POPULATION_RANGES, None, 1).key, "7d");
    }

    #[test]
    fn the_login_filter_reads_ips_accounts_and_names() {
        assert_eq!(parse_login_filter(None), LoginFilter::All);
        assert_eq!(parse_login_filter(Some("  ")), LoginFilter::All);
        assert_eq!(
            parse_login_filter(Some("127.0.0.1")),
            LoginFilter::Ip(0x0100_007f)
        );
        assert_eq!(
            parse_login_filter(Some("account: 42")),
            LoginFilter::Account(42)
        );
        assert_eq!(
            parse_login_filter(Some("Bubble Master")),
            LoginFilter::CharacterName("Bubble Master".into())
        );
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(query_encode("Bubble Master"), "Bubble%20Master");
        assert_eq!(query_encode("a&b=c"), "a%26b%3Dc");
    }
}
