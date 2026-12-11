//! Economy, Items and Trades pages.

use axum::extract::{Query, State};
use axum::response::Html;

use crate::AppState;
use crate::chart::{LineChart, Series};
use crate::html::{escape, format_count, page, range_links, stat_tile, table, time_tag};
use crate::pages::{PageResult, Range, RangeQuery, pick_range, query_encode, unix_now};
use crate::queries_economy as q;

const DAY: i64 = 86_400;

const ECONOMY_RANGES: [Range; 3] = [
    Range {
        key: "24h",
        secs: DAY,
        bucket: 1_800,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: 4 * 3_600,
    },
    Range {
        key: "30d",
        secs: 30 * DAY,
        bucket: DAY,
    },
];

/// One interval between two gold censuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerRow {
    pub held_change: i64,
    pub npc_net: i64,
    pub loot_rolled: i64,
    /// Change in held gold that NPC trades do not explain.
    pub unexplained: i64,
    /// More gold appeared than every monster in the interval carried.
    pub suspicious: bool,
}

/// Compare the change in held gold with what NPCs and monster loot can account for.
///
/// Gold enters inventories from NPCs and from monster loot, and leaves through NPCs, drops
/// and decay. So the part NPCs do not explain can never honestly exceed the gold rolled
/// into monster loot; if it does, gold came from somewhere else.
pub fn ledger_row(held_before: i64, held_now: i64, given: i64, taken: i64, loot: i64) -> LedgerRow {
    let held_change = held_now - held_before;
    let npc_net = given - taken;
    let unexplained = held_change - npc_net;
    LedgerRow {
        held_change,
        npc_net,
        loot_rolled: loot,
        unexplained,
        suspicious: unexplained > loot,
    }
}

fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{}", format_count(n))
    } else {
        format_count(n)
    }
}

fn character_link(name: Option<&str>, fallback_id: i64) -> String {
    match name {
        Some(name) => format!(
            r#"<a href="/logins?q={}">{}</a>"#,
            escape(&query_encode(name)),
            escape(name)
        ),
        None => format!("#{fallback_id}"),
    }
}

fn account_link(id: i64) -> String {
    format!(r#"<a href="/logins?q=account:{id}">{id}</a>"#)
}

pub async fn economy(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&ECONOMY_RANGES, rq.range.as_deref(), 1);
    let since = now - range.secs;

    let censuses = q::gold_censuses(db, now - 30 * DAY).await?;
    let (given, taken) = q::npc_gold_between(db, since, now + 1).await?;
    let loot = q::loot_gold_between(db, since, now + 1).await?;

    let mut body = range_links(
        "/economy",
        range.key,
        &[("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")],
    );
    body.push_str(r#"<div class="tiles">"#);
    match censuses.last() {
        Some(c) => {
            body.push_str(&stat_tile(
                "Gold held by characters",
                &format_count(c.held_gold),
                &format!("inventories and depots, counted {}", time_tag(c.time)),
            ));
            body.push_str(&stat_tile(
                "Gold in the bank",
                &format_count(c.bank_gold),
                "",
            ));
        }
        None => body.push_str(&stat_tile(
            "Gold held by characters",
            "–",
            "first count runs within an hour",
        )),
    }
    body.push_str(&stat_tile(
        "NPCs gave",
        &format_count(given),
        "gold paid to players",
    ));
    body.push_str(&stat_tile(
        "NPCs took",
        &format_count(taken),
        "gold paid by players",
    ));
    body.push_str(&stat_tile(
        "Rolled into monster loot",
        &format_count(loot),
        "most a player could have looted",
    ));
    body.push_str("</div>");

    let npc = q::npc_gold_series(db, since, range.bucket).await?;
    let npc_times: Vec<i64> = npc.iter().map(|p| p.0).collect();
    let loot_series = q::loot_gold_series(db, since, range.bucket).await?;
    let loot_times: Vec<i64> = loot_series.iter().map(|p| p.0).collect();
    body.push_str(r#"<div class="charts">"#);
    body.push_str(
        &LineChart {
            title: "Gold through NPCs",
            subtitle: "Gold NPCs and scripts paid to players and took from them, total per point.",
            unit: "gold",
            times: &npc_times,
            series: vec![
                Series {
                    name: "Given to players",
                    values: npc.iter().map(|p| p.1).collect(),
                },
                Series {
                    name: "Taken from players",
                    values: npc.iter().map(|p| p.2).collect(),
                },
            ],
        }
        .render(),
    );
    body.push_str(
        &LineChart {
            title: "Gold rolled into monster loot",
            subtitle: "Coins monsters spawned with, total per point.",
            unit: "gold",
            times: &loot_times,
            series: vec![Series {
                name: "Loot gold",
                values: loot_series.iter().map(|p| p.1).collect(),
            }],
        }
        .render(),
    );
    body.push_str("</div>");

    // Gold ledger: one row per pair of consecutive censuses, newest first.
    let mut ledger = Vec::new();
    for pair in censuses.windows(2).rev() {
        let (prev, cur) = (&pair[0], &pair[1]);
        let (given, taken) = q::npc_gold_between(db, prev.time, cur.time).await?;
        let loot = q::loot_gold_between(db, prev.time, cur.time).await?;
        let row = ledger_row(prev.held_gold, cur.held_gold, given, taken, loot);
        let verdict = if row.suspicious {
            r#"<span class="warn">Check: more gold appeared than monsters carried</span>"#
                .to_string()
        } else {
            "Within what loot explains".to_string()
        };
        ledger.push(vec![
            time_tag(cur.time),
            verdict,
            signed(row.held_change),
            signed(row.npc_net),
            format_count(row.loot_rolled),
            signed(row.unexplained),
        ]);
    }
    body.push_str(r#"<section class="card"><h2>Gold ledger</h2><p class="sub">Between two daily counts, held gold can grow by what NPCs paid plus what players looted. Growth beyond all the gold monsters carried has no honest source: gold taken out of houses or off the ground explains some of it, a dupe explains the rest. Counts use each character's last save.</p>"#);
    body.push_str(&table(
        &[
            "Count taken",
            "Verdict",
            "Held gold change",
            "NPC net",
            "Loot rolled",
            "Not explained by NPCs",
        ],
        &ledger,
    ));
    body.push_str("</section>");

    let receivers = q::top_npc_gold_receivers(db, since, 25).await?;
    let rows: Vec<Vec<String>> = receivers
        .iter()
        .map(|r| {
            vec![
                character_link(r.name.as_deref(), r.player_id),
                format_count(r.given),
                format_count(r.taken),
                signed(r.given - r.taken),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Most gold received from NPCs</h2><p class="sub">In this range.</p>"#);
    body.push_str(&table(&["Character", "Received", "Paid", "Net"], &rows));
    body.push_str("</section>");

    let rich = q::richest_characters(db, 25).await?;
    let rows: Vec<Vec<String>> = rich
        .iter()
        .map(|r| {
            vec![
                character_link(Some(&r.name), 0),
                r.level.to_string(),
                account_link(r.account_id),
                format_count(r.held_gold),
                format_count(r.bank_gold),
                format_count(r.held_gold + r.bank_gold),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Richest characters</h2><p class="sub">Coins in inventory and depot plus bank balance, from each character's last save.</p>"#);
    body.push_str(&table(
        &["Character", "Level", "Account", "Coins", "Bank", "Total"],
        &rows,
    ));
    body.push_str("</section>");
    Ok(Html(page("Economy", "/economy", &body)))
}

pub async fn items(State(state): State<AppState>) -> PageResult {
    let db = &state.db;
    let times = q::latest_item_census_times(db).await?;
    let mut body = String::new();
    let Some(&latest) = times.first() else {
        body.push_str(r#"<div class="card">No item count yet. The dashboard takes the first one within an hour of starting, then one a day.</div>"#);
        return Ok(Html(page("Items", "/items", &body)));
    };
    body.push_str(&format!(
        r#"<p class="sub">Items in saved inventories and depots, counted {}. Stack sizes are summed; for runes the count is charges. Item numbers are 7.72 type ids.</p>"#,
        time_tag(latest)
    ));

    body.push_str(r#"<section class="card"><h2>Biggest changes since the previous count</h2>"#);
    match times.get(1) {
        Some(&before) => {
            body.push_str(&format!(
                r#"<p class="sub">Compared with the count of {}.</p>"#,
                time_tag(before)
            ));
            let changes = q::item_changes(db, before, latest, 100).await?;
            let rows: Vec<Vec<String>> = changes
                .iter()
                .map(|c| {
                    let percent = if c.before > 0 {
                        format!(
                            "{:+.0}%",
                            (c.now - c.before) as f64 * 100.0 / c.before as f64
                        )
                    } else {
                        "new".to_string()
                    };
                    vec![
                        c.item_type.to_string(),
                        format_count(c.before),
                        format_count(c.now),
                        signed(c.now - c.before),
                        percent,
                    ]
                })
                .collect();
            body.push_str(&table(
                &["Item type", "Before", "Now", "Change", "Percent"],
                &rows,
            ));
        }
        None => body.push_str(
            r#"<p class="sub">Needs a second count; the next one is a day after the first.</p>"#,
        ),
    }
    body.push_str("</section>");

    let counts = q::item_counts(db, latest, 200).await?;
    let rows: Vec<Vec<String>> = counts
        .iter()
        .map(|(t, n)| vec![t.to_string(), format_count(*n)])
        .collect();
    body.push_str(
        r#"<section class="card"><h2>Most numerous items</h2><p class="sub">Top 200.</p>"#,
    );
    body.push_str(&table(&["Item type", "Count"], &rows));
    body.push_str("</section>");
    Ok(Html(page("Items", "/items", &body)))
}

pub async fn trades(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&ECONOMY_RANGES, rq.range.as_deref(), 1);
    let mut body = range_links(
        "/trades",
        range.key,
        &[("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")],
    );

    let flows = q::top_account_flows(db, now - range.secs, 50).await?;
    let rows: Vec<Vec<String>> = flows
        .iter()
        .map(|f| {
            vec![
                account_link(f.from_account),
                account_link(f.to_account),
                format_count(f.trades),
                format_count(f.coins_sent),
                format_count(f.items_sent),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Biggest movers between accounts</h2><p class="sub">What one account handed to another in player trades in this range. A large amount one way with little coming back is how gold selling and mule accounts look.</p>"#);
    body.push_str(&table(
        &[
            "From account",
            "To account",
            "Trades",
            "Gold sent",
            "Items sent",
        ],
        &rows,
    ));
    body.push_str("</section>");

    let recent = q::recent_transfers(db, 300).await?;
    let rows: Vec<Vec<String>> = recent
        .iter()
        .map(|t| {
            vec![
                time_tag(t.time),
                character_link(t.from_name.as_deref(), t.from_account),
                character_link(t.to_name.as_deref(), t.to_account),
                t.item_type.to_string(),
                format_count(t.count),
                format_count(t.contained_items),
                format_count(t.coin_value),
            ]
        })
        .collect();
    body.push_str(r#"<section class="card"><h2>Recent player trades</h2><p class="sub">Newest 300 first. Each trade is two rows, one per item handed over.</p>"#);
    body.push_str(&table(
        &[
            "Time",
            "From",
            "To",
            "Item type",
            "Count",
            "Items inside",
            "Gold inside",
        ],
        &rows,
    ));
    body.push_str("</section>");
    Ok(Html(page("Trades", "/trades", &body)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_that_npcs_and_loot_explain_is_not_flagged() {
        // Held +1,500: NPCs net +500, so 1,000 came from elsewhere; monsters carried 4,000.
        let row = ledger_row(10_000, 11_500, 800, 300, 4_000);
        assert_eq!(row.held_change, 1_500);
        assert_eq!(row.npc_net, 500);
        assert_eq!(row.unexplained, 1_000);
        assert!(!row.suspicious);
    }

    #[test]
    fn growth_beyond_all_monster_gold_is_flagged() {
        let row = ledger_row(10_000, 60_000, 0, 0, 4_000);
        assert_eq!(row.unexplained, 50_000);
        assert!(row.suspicious);
    }

    #[test]
    fn shrinking_gold_is_never_flagged() {
        let row = ledger_row(10_000, 2_000, 0, 5_000, 0);
        assert_eq!(row.unexplained, -3_000);
        assert!(!row.suspicious);
    }
}
