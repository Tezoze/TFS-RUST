//! World page (kills, deaths, player kills, where characters spend time) and Progress
//! page (experience and levels).

use axum::extract::{Query, State};
use axum::response::Html;
use serde::Deserialize;

use crate::AppState;
use crate::chart::{LineChart, Series};
use crate::heatmap;
use crate::html::{escape, format_count, page, range_links, stat_tile, table, time_tag};
use crate::pages::{PageResult, Range, RangeQuery, pick_range, query_encode, unix_now};
use crate::queries_world::{self as q, Progress, ProgressOrder};

const DAY: i64 = 86_400;
const WORLD_RANGES: [Range; 3] = [
    Range {
        key: "24h",
        secs: DAY,
        bucket: 3_600,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: 6 * 3_600,
    },
    Range {
        key: "30d",
        secs: 30 * DAY,
        bucket: DAY,
    },
];
const RANGE_LABELS: [(&str, &str); 3] = [("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")];
/// The ground floor, shown when no floor is picked and it has data.
const GROUND_FLOOR: i64 = 7;

fn name_link(name: &str) -> String {
    format!(
        r#"<a href="/logins?q={}">{}</a>"#,
        escape(&query_encode(name)),
        escape(name)
    )
}

fn account_link(id: i64) -> String {
    format!(r#"<a href="/logins?q=account:{id}">{id}</a>"#)
}

#[derive(Deserialize, Default)]
pub struct WorldQuery {
    range: Option<String>,
    floor: Option<i64>,
    /// `all` shows the whole floor instead of the busy area (only with map pictures).
    view: Option<String>,
}

/// The floor to draw: the one asked for if it has data, else the ground floor if it has
/// data, else the busiest.
pub fn pick_floor(wanted: Option<i64>, floors: &[(i64, i64)]) -> Option<i64> {
    let has = |z: i64| floors.iter().any(|&(f, _)| f == z);
    match wanted {
        Some(z) if has(z) => Some(z),
        _ if has(GROUND_FLOOR) => Some(GROUND_FLOOR),
        _ => floors.first().map(|&(z, _)| z),
    }
}

pub async fn world(State(state): State<AppState>, Query(wq): Query<WorldQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&WORLD_RANGES, wq.range.as_deref(), 1);
    let since = now - range.secs;
    let mut body = range_links("/world", range.key, &RANGE_LABELS);

    let totals = q::death_totals_since(db, since).await?;
    let window = q::kill_census_window(db, since).await?;
    let races = match window {
        Some((base, latest)) => q::race_kills(db, base, latest).await?,
        None => Vec::new(),
    };
    let monsters_killed: i64 = races
        .iter()
        .filter(|r| r.name != "human")
        .map(|r| r.killed)
        .sum();

    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Monsters killed",
        &format_count(monsters_killed),
        "by players, between the kill snapshots",
    ));
    body.push_str(&stat_tile(
        "Character deaths",
        &format_count(totals.deaths),
        "all causes",
    ));
    body.push_str(&stat_tile(
        "Killed by players",
        &format_count(totals.by_players),
        &format!("{} unjustified", format_count(totals.unjustified)),
    ));
    body.push_str("</div>");

    let series = q::death_series(db, since, range.bucket).await?;
    let times: Vec<i64> = series.iter().map(|p| p.0).collect();
    body.push_str(r#"<div class="charts">"#);
    body.push_str(
        &LineChart {
            title: "Character deaths",
            subtitle: "Deaths per point, and how many of them were by another player.",
            unit: "deaths",
            times: &times,
            series: vec![
                Series {
                    name: "All deaths",
                    values: series.iter().map(|p| p.1).collect(),
                },
                Series {
                    name: "By players",
                    values: series.iter().map(|p| p.2).collect(),
                },
            ],
        }
        .render(),
    );
    body.push_str("</div>");

    // Where characters spend time.
    let floors = q::floors(db, since).await?;
    body.push_str(r#"<section class="card"><h2>Where characters spend time</h2><p class="sub">Each online character's position is noted once a minute. A cell that stays dark around the clock with one character in it is worth a look on the Client activity page.</p>"#);
    if let Some(floor) = pick_floor(wq.floor, &floors) {
        let mut sorted = floors.clone();
        sorted.sort_by_key(|&(z, _)| z);
        body.push_str(r#"<nav class="ranges">"#);
        for (z, _) in &sorted {
            let class = if *z == floor { "on" } else { "" };
            body.push_str(&format!(
                r#"<a class="{class}" href="/world?range={}&amp;floor={z}{view}">Floor {z}</a>"#,
                range.key,
                view = if wq.view.as_deref() == Some("all") {
                    "&amp;view=all"
                } else {
                    ""
                }
            ));
        }
        body.push_str("</nav>");
        let cells = q::heat_cells(db, since, floor).await?;
        let backdrop = state.map_pictures.as_ref().and_then(|p| p.backdrop(floor));
        let whole = wq.view.as_deref() == Some("all");
        if backdrop.is_some() {
            let (busy, all) = if whole { ("", "on") } else { ("on", "") };
            body.push_str(&format!(
                r#"<nav class="ranges"><a class="{busy}" href="/world?range={key}&amp;floor={floor}">Busy area</a><a class="{all}" href="/world?range={key}&amp;floor={floor}&amp;view=all">Whole floor</a></nav>"#,
                key = range.key
            ));
        }
        body.push_str(&heatmap::render(&cells, backdrop.as_ref(), whole));
    } else {
        body.push_str(&heatmap::render(&[], None, false));
    }
    body.push_str("</section>");

    let rows: Vec<Vec<String>> = races
        .iter()
        .take(100)
        .map(|r| {
            vec![
                escape(&r.name),
                format_count(r.killed),
                format_count(r.killed_players),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Kills by creature</h2>"#);
    if window.is_some() {
        body.push_str(r#"<p class="sub">How often each creature was killed and how many characters it killed, top 100. Counted between two hourly snapshots of the game's kill statistics, so it lags by up to an hour. "human" is characters.</p>"#);
    } else {
        body.push_str(r#"<p class="sub">Needs two hourly snapshots of the game's kill statistics; the dashboard takes one every hour it runs.</p>"#);
    }
    body.push_str(&table(
        &["Creature", "Killed", "Characters it killed"],
        &rows,
    ));
    body.push_str("</section>");

    let killers = q::top_player_killers(db, since, 50).await?;
    let rows: Vec<Vec<String>> = killers
        .iter()
        .map(|(name, kills, unjustified)| {
            vec![
                name_link(name),
                format_count(*kills),
                format_count(*unjustified),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Player killers</h2><p class="sub">Characters that landed the last hit on another character.</p>"#);
    body.push_str(&table(&["Character", "Kills", "Unjustified"], &rows));
    body.push_str("</section>");

    let deaths = q::recent_deaths(db, since, 200).await?;
    let rows: Vec<Vec<String>> = deaths
        .iter()
        .map(|d| {
            let killer = if d.by_player {
                name_link(&d.killed_by)
            } else {
                escape(&d.killed_by)
            };
            let kind = match (d.by_player, d.unjustified) {
                (true, true) => "Player, unjustified",
                (true, false) => "Player",
                _ => "",
            };
            vec![
                time_tag(d.time),
                name_link(&d.player_name),
                account_link(d.account_id),
                d.level.to_string(),
                killer,
                kind.to_string(),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Recent deaths</h2><p class="sub">Newest 200 in this range.</p>"#);
    body.push_str(&table(
        &["Time", "Character", "Account", "Level", "Killed by", ""],
        &rows,
    ));
    body.push_str("</section>");
    Ok(Html(page("World", "/world", &body)))
}

/// Experience per hour of hunting (minutes in which experience was gained).
pub fn exp_per_hour(exp: i64, hunting_minutes: i64) -> i64 {
    if hunting_minutes <= 0 {
        return 0;
    }
    exp.saturating_mul(60) / hunting_minutes
}

fn progress_cells(p: &Progress) -> Vec<String> {
    let name = match p.player_name.as_deref() {
        Some(n) => name_link(n),
        None => format!("#{}", p.player_id),
    };
    let levels = if p.level_from > 0 && p.level_to > p.level_from {
        format!(
            "{} to {} (+{})",
            p.level_from,
            p.level_to,
            p.level_to - p.level_from
        )
    } else {
        p.level_to.to_string()
    };
    vec![
        name,
        account_link(p.account_id),
        levels,
        format_count(p.exp),
        format_count(exp_per_hour(p.exp, p.hunting_minutes)),
        crate::html::format_duration(p.hunting_minutes * 60),
    ]
}

const PROGRESS_HEADERS: [&str; 6] = [
    "Character",
    "Account",
    "Level",
    "Experience",
    "Per hunting hour",
    "Time hunting",
];

pub async fn progress(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&WORLD_RANGES, rq.range.as_deref(), 1);
    let since = now - range.secs;
    let mut body = range_links("/progress", range.key, &RANGE_LABELS);

    let series = q::exp_series(db, since, range.bucket).await?;
    let times: Vec<i64> = series.iter().map(|p| p.0).collect();
    let total: i64 = series.iter().map(|p| p.1).sum();
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Experience gained",
        &format_count(total),
        "from kills, all characters",
    ));
    body.push_str("</div>");
    body.push_str(r#"<div class="charts">"#);
    body.push_str(
        &LineChart {
            title: "Experience from kills",
            subtitle: "All characters together, total per point.",
            unit: "experience",
            times: &times,
            series: vec![Series {
                name: "Experience",
                values: series.iter().map(|p| p.1).collect(),
            }],
        }
        .render(),
    );
    body.push_str("</div>");

    let top = q::top_progress(db, since, ProgressOrder::Experience, 50).await?;
    let rows: Vec<Vec<String>> = top.iter().map(progress_cells).collect();
    body.push_str(r#"<section class="card"><h2>Most experience</h2><p class="sub">Experience from kills in this range. "Per hunting hour" only counts minutes in which the character gained experience, so it compares hunting speed, not time online. A rate far above characters of the same level is worth a look.</p>"#);
    body.push_str(&table(&PROGRESS_HEADERS, &rows));
    body.push_str("</section>");

    let top = q::top_progress(db, since, ProgressOrder::Levels, 50).await?;
    let rows: Vec<Vec<String>> = top.iter().map(progress_cells).collect();
    body.push_str(r#"<section class="card"><h2>Most levels gained</h2><p class="sub">From the lowest to the highest level seen in this range.</p>"#);
    body.push_str(&table(&PROGRESS_HEADERS, &rows));
    body.push_str("</section>");
    Ok(Html(page("Progress", "/progress", &body)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_asked_for_wins_then_the_ground_floor_then_the_busiest() {
        let floors = [(8, 900), (7, 500), (10, 20)];
        assert_eq!(pick_floor(Some(10), &floors), Some(10));
        assert_eq!(pick_floor(Some(3), &floors), Some(7));
        assert_eq!(pick_floor(None, &floors), Some(7));
        assert_eq!(pick_floor(None, &[(8, 900), (10, 20)]), Some(8));
        assert_eq!(pick_floor(None, &[]), None);
    }

    #[test]
    fn experience_per_hour_uses_hunting_minutes() {
        assert_eq!(exp_per_hour(30_000, 30), 60_000);
        assert_eq!(exp_per_hour(500, 0), 0);
    }
}
