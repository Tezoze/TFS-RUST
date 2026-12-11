//! Security, Client activity and GM log pages. Everything here is for a person to read and
//! judge: nothing on these pages bans, kicks or changes a character.

use axum::extract::{Query, State};
use axum::response::Html;
use serde::Deserialize;

use crate::AppState;
use crate::chart::{LineChart, Series};
use crate::detect::{
    EVEN_SPREAD_PERCENT_MAX, EVEN_TALK_GAPS_MIN, EVEN_USE_GAPS_PER_MINUTE_MIN, spread_percent,
};
use crate::html::{escape, format_count, format_ip, page, range_links, stat_tile, table, time_tag};
use crate::pages::{PageResult, Range, RangeQuery, pick_range, query_encode, unix_now};
use crate::queries_security::{self as q, ActivityOrder, ActivityRow, TimingRow};
use crate::queries_suspects::even_spread_factor;

const DAY: i64 = 86_400;

const SECURITY_RANGES: [Range; 3] = [
    Range {
        key: "24h",
        secs: DAY,
        bucket: 900,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: 2 * 3_600,
    },
    Range {
        key: "30d",
        secs: 30 * DAY,
        bucket: 8 * 3_600,
    },
];
const RANGE_LABELS: [(&str, &str); 3] = [("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")];

/// An account seen on this many addresses in the range is listed.
const ROVING_MIN_IPS: i64 = 4;

fn ip_link(packed: u32) -> String {
    let ip = format_ip(packed);
    format!(r#"<a href="/logins?q={ip}">{ip}</a>"#)
}

fn account_link(id: i64) -> String {
    format!(r#"<a href="/logins?q=account:{id}">{id}</a>"#)
}

fn character_link(name: Option<&str>, player_id: i64) -> String {
    match name {
        Some(name) => format!(
            r#"<a href="/logins?q={}">{}</a>"#,
            escape(&query_encode(name)),
            escape(name)
        ),
        None => format!("#{player_id}"),
    }
}

/// Turn a comma-separated id list from the database into links, showing at most `max`.
pub fn account_list_links(list: &str, max: usize) -> String {
    let ids: Vec<i64> = list
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    let mut out: Vec<String> = ids.iter().take(max).map(|id| account_link(*id)).collect();
    if ids.len() > max {
        out.push(format!("and {} more", ids.len() - max));
    }
    out.join(", ")
}

pub async fn security(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&SECURITY_RANGES, rq.range.as_deref(), 0);
    let since = now - range.secs;
    let mut body = range_links("/security", range.key, &RANGE_LABELS);

    let totals = q::failure_totals_since(db, since).await?;
    let shared = q::shared_ips(db, since, 100).await?;
    let roving = q::roving_accounts(db, since, ROVING_MIN_IPS, 100).await?;
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Failed logins",
        &format_count(totals.failures),
        &format!("from {} addresses", format_count(totals.ips)),
    ));
    body.push_str(&stat_tile(
        "Accounts tried",
        &format_count(totals.accounts),
        "different account numbers with a failed login",
    ));
    body.push_str(&stat_tile(
        "Shared addresses",
        &format_count(i64::try_from(shared.len()).unwrap_or(i64::MAX)),
        "addresses used by more than one account",
    ));
    body.push_str(&stat_tile(
        "Roving accounts",
        &format_count(i64::try_from(roving.len()).unwrap_or(i64::MAX)),
        &format!("accounts seen on {ROVING_MIN_IPS} or more addresses"),
    ));
    body.push_str("</div>");

    let series = q::failure_series(db, since, range.bucket).await?;
    let times: Vec<i64> = series.iter().map(|p| p.0).collect();
    body.push_str(r#"<div class="charts">"#);
    body.push_str(
        &LineChart {
            title: "Failed logins",
            subtitle: "Wrong password or unknown account, total per point. A spike is someone guessing.",
            unit: "failures",
            times: &times,
            series: vec![Series {
                name: "Failed logins",
                values: series.iter().map(|p| p.1).collect(),
            }],
        }
        .render(),
    );
    body.push_str("</div>");

    let ips = q::top_failing_ips(db, since, 50).await?;
    let rows: Vec<Vec<String>> = ips
        .iter()
        .map(|r| {
            vec![
                ip_link(r.ip),
                format_count(r.failures),
                format_count(r.accounts_tried),
                time_tag(r.last),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Addresses with the most failed logins</h2><p class="sub">Many different accounts tried from one address is password guessing across accounts. The server already locks an address out after 20 failures in 30 minutes.</p>"#);
    body.push_str(&table(&["IP", "Failures", "Accounts tried", "Last"], &rows));
    body.push_str("</section>");

    let accounts = q::top_targeted_accounts(db, since, 50).await?;
    let rows: Vec<Vec<String>> = accounts
        .iter()
        .map(|r| {
            vec![
                account_link(r.account_number),
                format_count(r.failures),
                format_count(r.ips),
                time_tag(r.last),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Accounts with the most failed logins</h2><p class="sub">The account number the client sent. Failures from many addresses mean someone is after this account.</p>"#);
    body.push_str(&table(
        &["Account number", "Failures", "Addresses", "Last"],
        &rows,
    ));
    body.push_str("</section>");

    let rows: Vec<Vec<String>> = shared
        .iter()
        .map(|r| {
            vec![
                ip_link(r.ip),
                format_count(r.accounts),
                format_count(r.characters),
                account_list_links(&r.account_list, 12),
                time_tag(r.last),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Addresses used by more than one account</h2><p class="sub">Multi-clienting, mule accounts and shared households all look like this, so read it together with the Trades page.</p>"#);
    body.push_str(&table(
        &["IP", "Accounts", "Characters", "Account ids", "Last login"],
        &rows,
    ));
    body.push_str("</section>");

    let rows: Vec<Vec<String>> = roving
        .iter()
        .map(|r| {
            vec![
                account_link(r.account_id),
                format_count(r.ips),
                format_count(r.logins),
                time_tag(r.last),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Accounts seen on many addresses</h2><p class="sub">Account sharing, a sold account or a stolen one. A mobile connection also changes address often.</p>"#);
    body.push_str(&table(
        &["Account", "Addresses", "Logins", "Last login"],
        &rows,
    ));
    body.push_str("</section>");
    Ok(Html(page("Security", "/security", &body)))
}

fn activity_cells(r: &ActivityRow) -> Vec<String> {
    vec![
        character_link(r.player_name.as_deref(), r.player_id),
        account_link(r.account_id),
        format_count(r.peak_minute),
        format_count(r.packets / r.minutes.max(1)),
        format_count(r.minutes),
        format_count(r.walk),
        format_count(r.use_),
        format_count(r.talk),
        format_count(r.refusals),
        format_count(r.hotkey_uses_772),
    ]
}

/// Characters are listed for their talk timing only under this spread, in percent.
const TALK_SPREAD_SHOWN_MAX: f64 = 15.0;

fn format_ms(ms: f64) -> String {
    if ms >= 10_000.0 {
        format!("{:.0} s", ms / 1_000.0)
    } else if ms >= 1_000.0 {
        format!("{:.1} s", ms / 1_000.0)
    } else {
        format!("{ms:.0} ms")
    }
}

/// The table row for one character, or `None` when neither its item uses nor its talk
/// were even enough to list.
pub fn timing_cells(r: &TimingRow) -> Option<Vec<String>> {
    let talk_spread = spread_percent(r.talk_gaps, r.talk_gap_sum_ms, r.talk_gap_sumsq_ms)
        .filter(|_| r.talk_gaps >= EVEN_TALK_GAPS_MIN);
    let talk_listed = talk_spread.is_some_and(|p| p <= TALK_SPREAD_SHOWN_MAX);
    if r.even_use_minutes == 0 && !talk_listed {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "gap counts are far below 2^52")]
    let mean = |sum: f64, n: i64| {
        if n > 0 {
            format_ms(sum / n as f64)
        } else {
            String::new()
        }
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "a gap is at most ten minutes in ms"
    )]
    let shortest = r
        .use_gap_min_ms
        .map_or_else(String::new, |ms| format_ms(ms as f64));
    Some(vec![
        character_link(r.player_name.as_deref(), r.player_id),
        account_link(r.account_id),
        format_count(r.even_use_minutes),
        mean(r.use_gap_sum_ms, r.use_gaps),
        shortest,
        format_count(r.talk_gaps),
        mean(r.talk_gap_sum_ms, r.talk_gaps),
        talk_spread.map_or_else(String::new, |p| format!("{p:.1}%")),
    ])
}

const ACTIVITY_HEADERS: [&str; 10] = [
    "Character",
    "Account",
    "Peak per minute",
    "Average per minute",
    "Minutes",
    "Walk",
    "Use",
    "Talk",
    "Refused",
    "Hotkey uses",
];

pub async fn activity(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&SECURITY_RANGES, rq.range.as_deref(), 0);
    let since = now - range.secs;
    let mut body = range_links("/activity", range.key, &RANGE_LABELS);
    body.push_str(r#"<p class="sub">What each character's client sent, counted per minute while online. These are numbers to compare between players, not proof of anything.</p>"#);

    let sections = [
        (
            ActivityOrder::HotkeyUses,
            "Hotkey item uses on a client without hotkeys",
            "A 7.72 client cannot send these, so they come from a modified client or a bot. This is the strongest signal on the page.",
        ),
        (
            ActivityOrder::PeakMinute,
            "Busiest clients",
            "Ranked by the most packets in a single minute. A person tops out at a few hundred a minute in a fight.",
        ),
        (
            ActivityOrder::Refusals,
            "Most refused requests",
            "Requests the server answered with a cancel message (not possible, too far away, exhausted). Bots that spam actions collect far more than players do.",
        ),
    ];
    for (order, title, sub) in sections {
        let rows = q::top_activity(db, since, order, 50).await?;
        let cells: Vec<Vec<String>> = rows.iter().map(activity_cells).collect();
        body.push_str(&format!(
            r#"<section class="card"><h2>{title}</h2><p class="sub">{sub}</p>"#
        ));
        body.push_str(&table(&ACTIVITY_HEADERS, &cells));
        body.push_str("</section>");
    }
    let timing = q::timing_rows(
        db,
        since,
        EVEN_USE_GAPS_PER_MINUTE_MIN,
        even_spread_factor(),
        EVEN_TALK_GAPS_MIN,
        200,
    )
    .await?;
    let cells: Vec<Vec<String>> = timing.iter().filter_map(timing_cells).take(50).collect();
    body.push_str(&format!(
        r#"<section class="card"><h2>Timing that looks like a machine</h2><p class="sub">A hand never clicks or casts at exactly the same interval; a macro does. An even minute is one with {EVEN_USE_GAPS_PER_MINUTE_MIN} or more item uses spaced within {EVEN_SPREAD_PERCENT_MAX}% of each other. Talk spread is how much the gaps between talk packets (spells are talk) vary around their average over the whole range; under {EVEN_SPREAD_PERCENT_MAX}% is suspicious, and only characters under {TALK_SPREAD_SHOWN_MAX}% are listed for it.</p>"#
    ));
    body.push_str(&table(
        &[
            "Character",
            "Account",
            "Even use minutes",
            "Average use gap",
            "Shortest use gap",
            "Talk gaps",
            "Average talk gap",
            "Talk spread",
        ],
        &cells,
    ));
    body.push_str("</section>");
    Ok(Html(page("Client activity", "/activity", &body)))
}

#[derive(Deserialize, Default)]
pub struct GmQuery {
    q: Option<String>,
}

pub async fn gm_log(State(state): State<AppState>, Query(query): Query<GmQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let name = query.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let mut body = format!(
        r#"<form class="filter" method="get" action="/gm"><input name="q" value="{}" placeholder="Gamemaster character name" aria-label="Filter"><button>Filter</button></form>"#,
        escape(name.unwrap_or(""))
    );

    if name.is_none() {
        let counts = q::gm_command_counts(db, now - 30 * DAY).await?;
        let rows: Vec<Vec<String>> = counts
            .iter()
            .map(|(gm, player_id, n, last)| {
                let label = gm.clone().unwrap_or_else(|| format!("#{player_id}"));
                vec![
                    format!(
                        r#"<a href="/gm?q={}">{}</a>"#,
                        escape(&query_encode(&label)),
                        escape(&label)
                    ),
                    format_count(*n),
                    time_tag(*last),
                ]
            })
            .collect();
        body.push_str(r#"<section class="card"><h2>Commands per gamemaster</h2><p class="sub">Last 30 days. Tap a name to see only its commands.</p>"#);
        body.push_str(&table(&["Gamemaster", "Commands", "Last"], &rows));
        body.push_str("</section>");
    }

    let commands = q::gm_commands(db, name, 500).await?;
    let rows: Vec<Vec<String>> = commands
        .iter()
        .map(|c| {
            vec![
                time_tag(c.time),
                character_link(c.player_name.as_deref(), c.player_id),
                account_link(c.account_id),
                c.group_id.to_string(),
                format!("<code>{}</code>", escape(&c.command)),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Gamemaster commands</h2><p class="sub">Newest 500 first. Every command a character with gamemaster access ran, as typed (cut at 96 characters). These rows are kept until you delete them.</p>"#);
    body.push_str(&table(
        &["Time", "Character", "Account", "Group", "Command"],
        &rows,
    ));
    body.push_str("</section>");
    Ok(Html(page("GM log", "/gm", &body)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_list_becomes_links_and_says_how_many_it_left_out() {
        let html = account_list_links("3,7,12", 2);
        assert_eq!(
            html,
            r#"<a href="/logins?q=account:3">3</a>, <a href="/logins?q=account:7">7</a>, and 1 more"#
        );
        assert_eq!(account_list_links("", 5), "");
    }

    fn timing(even_use_minutes: i64, talk_gaps: i64, talk_factor: f64) -> TimingRow {
        #[expect(clippy::cast_precision_loss, reason = "small test numbers")]
        let n = talk_gaps as f64;
        TimingRow {
            player_id: 4,
            player_name: Some("Runner".into()),
            account_id: 9,
            even_use_minutes,
            use_gaps: 40,
            use_gap_sum_ms: 80_000.0,
            use_gap_min_ms: Some(1_900),
            talk_gaps,
            talk_gap_sum_ms: n * 20_000.0,
            talk_gap_sumsq_ms: n * 20_000.0 * 20_000.0 * talk_factor,
        }
    }

    #[test]
    fn a_character_is_listed_for_even_uses_or_for_even_talk_only() {
        // Uneven talk and no even minute: not listed.
        assert!(timing_cells(&timing(0, 200, 1.5)).is_none());
        // Even talk but too few gaps to judge: not listed.
        assert!(timing_cells(&timing(0, 10, 1.0)).is_none());
        let by_talk = timing_cells(&timing(0, 200, 1.0)).expect("even talk is listed");
        assert_eq!(by_talk[6], "20 s");
        assert_eq!(by_talk[7], "0.0%");
        let by_use = timing_cells(&timing(3, 10, 1.5)).expect("an even minute is listed");
        assert_eq!(by_use[2], "3");
        assert_eq!(by_use[3], "2.0 s");
        assert_eq!(by_use[4], "1.9 s");
        assert_eq!(by_use[7], "", "too few talk gaps to give a spread");
    }
}
