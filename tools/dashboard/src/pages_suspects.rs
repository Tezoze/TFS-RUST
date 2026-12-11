//! Suspects page: accounts ranked by the rules in [`crate::detect`]. Read-only; nothing
//! here bans, kicks or changes a character.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::response::Html;

use crate::AppState;
use crate::detect::{
    EVEN_USE_MINUTES_MIN, PACKET_PEAK_MIN, REFUSALS_MIN_MINUTES, REFUSALS_PER_MINUTE_MIN, Signal,
    SignalKind, Suspect, active_minutes_threshold, is_even_talk, is_one_way, rank, spread_percent,
};
use crate::html::{
    escape, format_count, format_duration, format_ip, page, range_links, stat_tile, table, utc_text,
};
use crate::pages::{PageResult, Range, RangeQuery, pick_range, query_encode, unix_now};
use crate::queries_suspects::{self as q, ActivityFacts, LoginAfterFailures, PairFlow};

const DAY: i64 = 86_400;
const SUSPECT_RANGES: [Range; 3] = [
    Range {
        key: "24h",
        secs: DAY,
        bucket: DAY,
    },
    Range {
        key: "7d",
        secs: 7 * DAY,
        bucket: DAY,
    },
    Range {
        key: "30d",
        secs: 30 * DAY,
        bucket: DAY,
    },
];
/// Accounts listed.
const MAX_SUSPECTS: usize = 100;
/// Character names shown per account.
const MAX_NAMES: usize = 3;

pub fn activity_signals(facts: &ActivityFacts, active_minutes_min: i64) -> Vec<Signal> {
    let mut out = Vec::new();
    let mut push = |kind, detail| {
        out.push(Signal {
            account_id: facts.account_id,
            kind,
            detail,
        });
    };
    if facts.hotkey_uses_772 > 0 {
        push(
            SignalKind::HotkeyWithoutHotkeys,
            format!("{} uses", format_count(facts.hotkey_uses_772)),
        );
    }
    if facts.peak_minute >= PACKET_PEAK_MIN {
        push(
            SignalKind::PacketRate,
            format!("{} packets in one minute", format_count(facts.peak_minute)),
        );
    }
    if facts.active_minutes >= active_minutes_min {
        push(
            SignalKind::ActiveTime,
            format!("active for {}", format_duration(facts.active_minutes * 60)),
        );
    }
    if facts.even_use_minutes >= EVEN_USE_MINUTES_MIN {
        push(
            SignalKind::EvenUseTiming,
            format!(
                "{} minutes of evenly spaced item uses",
                format_count(facts.even_use_minutes)
            ),
        );
    }
    if is_even_talk(
        facts.talk_gaps,
        facts.talk_gap_sum_ms,
        facts.talk_gap_sumsq_ms,
    ) {
        #[expect(clippy::cast_precision_loss, reason = "gap counts are far below 2^52")]
        let mean_secs = facts.talk_gap_sum_ms / facts.talk_gaps as f64 / 1_000.0;
        let spread = spread_percent(
            facts.talk_gaps,
            facts.talk_gap_sum_ms,
            facts.talk_gap_sumsq_ms,
        )
        .unwrap_or(0.0);
        push(
            SignalKind::EvenTalkTiming,
            format!(
                "{} gaps averaging {mean_secs:.1} s with a spread of {spread:.1}%",
                format_count(facts.talk_gaps)
            ),
        );
    }
    if facts.active_minutes >= REFUSALS_MIN_MINUTES
        && facts.refusals >= REFUSALS_PER_MINUTE_MIN * facts.active_minutes
    {
        push(
            SignalKind::Refusals,
            format!(
                "{} refused over {} active minutes",
                format_count(facts.refusals),
                format_count(facts.active_minutes)
            ),
        );
    }
    out
}

pub fn pair_signals(flow: &PairFlow) -> Vec<Signal> {
    let mut out = Vec::new();
    if is_one_way(flow.gold_sent, flow.gold_back) {
        let numbers = format!(
            "{} gold; came back: {} gold, {} other items",
            format_count(flow.gold_sent),
            format_count(flow.gold_back),
            format_count(flow.items_back)
        );
        out.push(Signal {
            account_id: flow.from_account,
            kind: SignalKind::OneWayGoldSent,
            detail: format!("to account {}: {numbers}", flow.to_account),
        });
        out.push(Signal {
            account_id: flow.to_account,
            kind: SignalKind::OneWayGoldReceived,
            detail: format!("from account {}: {numbers}", flow.from_account),
        });
    }
    if flow.same_address {
        out.push(Signal {
            account_id: flow.from_account,
            kind: SignalKind::SameAddressTrade,
            detail: format!(
                "with account {} ({} gold sent)",
                flow.to_account,
                format_count(flow.gold_sent)
            ),
        });
    }
    out
}

fn login_signal(row: &LoginAfterFailures) -> Signal {
    Signal {
        account_id: row.account_id,
        kind: SignalKind::LoginAfterFailures,
        detail: format!(
            "{} failed tries from {} before the login at {}",
            format_count(row.failures),
            format_ip(row.ip),
            utc_text(row.first_login)
        ),
    }
}

fn signals_html(suspect: &Suspect) -> String {
    let mut out = String::from(r#"<ul class="signals">"#);
    for s in &suspect.signals {
        out.push_str(&format!(
            "<li><strong>{}</strong> (+{}): {}</li>",
            escape(s.kind.label()),
            s.kind.weight(),
            escape(&s.detail)
        ));
    }
    out.push_str("</ul>");
    out
}

fn names_html(names: Option<&Vec<String>>) -> String {
    let Some(names) = names else {
        return String::new();
    };
    let mut parts: Vec<String> = names
        .iter()
        .take(MAX_NAMES)
        .map(|n| {
            format!(
                r#"<a href="/logins?q={}">{}</a>"#,
                escape(&query_encode(n)),
                escape(n)
            )
        })
        .collect();
    if names.len() > MAX_NAMES {
        parts.push(format!("and {} more", names.len() - MAX_NAMES));
    }
    parts.join(", ")
}

/// Every signal raised for the time since `since`, for a range `range_secs` long.
pub async fn collect_signals(
    db: &crate::queries::Db,
    since: i64,
    range_secs: i64,
) -> Result<Vec<Signal>, sqlx::Error> {
    let active_min = active_minutes_threshold(range_secs);
    let mut signals = Vec::new();
    for facts in q::activity_facts(db, since, active_min).await? {
        signals.extend(activity_signals(&facts, active_min));
    }
    for (account_id, longest) in q::long_sessions(db, since).await? {
        signals.push(Signal {
            account_id,
            kind: SignalKind::LongSession,
            detail: format!("longest session {}", format_duration(longest)),
        });
    }
    for flow in q::pair_flows(db, since).await? {
        signals.extend(pair_signals(&flow));
    }
    for row in q::logins_after_failures(db, since).await? {
        signals.push(login_signal(&row));
    }
    Ok(signals)
}

pub async fn suspects(State(state): State<AppState>, Query(rq): Query<RangeQuery>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let range = pick_range(&SUSPECT_RANGES, rq.range.as_deref(), 1);
    let since = now - range.secs;
    let signals = collect_signals(db, since, range.secs).await?;

    let mut ranked = rank(signals);
    let total = ranked.len();
    let strongest = ranked.first().map_or(0, |s| s.score);
    ranked.truncate(MAX_SUSPECTS);

    let ids: Vec<i64> = ranked.iter().map(|s| s.account_id).collect();
    let mut names: HashMap<i64, Vec<String>> = HashMap::new();
    for (account_id, name) in q::character_names(db, &ids).await? {
        names.entry(account_id).or_default().push(name);
    }

    let mut body = range_links(
        "/suspects",
        range.key,
        &[("24h", "24 hours"), ("7d", "7 days"), ("30d", "30 days")],
    );
    body.push_str(r#"<p class="sub">Accounts that crossed at least one rule in this range, highest score first. This is a reading order, not a verdict: the server never bans, kicks or changes anyone because of it. Each line shows the numbers behind it.</p>"#);
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Accounts flagged",
        &format_count(i64::try_from(total).unwrap_or(i64::MAX)),
        "crossed at least one rule",
    ));
    body.push_str(&stat_tile(
        "Highest score",
        &strongest.to_string(),
        "points of the top account",
    ));
    body.push_str("</div>");

    body.push_str(r#"<section class="card"><h2>Accounts to look at</h2>"#);
    if total > MAX_SUSPECTS {
        body.push_str(&format!(
            r#"<p class="sub">Showing the top {MAX_SUSPECTS} of {total}.</p>"#
        ));
    }
    if ranked.is_empty() {
        body.push_str(r#"<p class="sub">No account crossed a rule in this range.</p>"#);
    }
    for s in &ranked {
        body.push_str(&format!(
            r#"<div class="suspect"><div class="who"><span class="score">{score}</span> <a href="/logins?q=account:{id}">Account {id}</a> <span class="sub">{names}</span></div>{signals}</div>"#,
            score = s.score,
            id = s.account_id,
            names = names_html(names.get(&s.account_id)),
            signals = signals_html(s),
        ));
    }
    body.push_str("</section>");

    let rules: Vec<Vec<String>> = SignalKind::ALL
        .iter()
        .map(|k| vec![escape(k.label()), k.weight().to_string(), escape(&k.rule())])
        .collect();
    body.push_str(r#"<section class="card"><h2>The rules</h2><p class="sub">A rule adds its points once per account. The thresholds are constants in <code>tools/dashboard/src/detect.rs</code>.</p>"#);
    body.push_str(&table(&["Signal", "Points", "What it looks for"], &rules));
    body.push_str("</section>");
    Ok(Html(page("Suspects", "/suspects", &body)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_account_raises_nothing_and_a_loud_one_raises_each_rule() {
        let quiet = ActivityFacts {
            account_id: 1,
            active_minutes: 120,
            peak_minute: 240,
            refusals: 300,
            hotkey_uses_772: 0,
            even_use_minutes: 2,
            talk_gaps: 400,
            talk_gap_sum_ms: 400.0 * 9_000.0,
            talk_gap_sumsq_ms: 400.0 * 9_000.0 * 9_000.0 * 1.4,
        };
        assert!(activity_signals(&quiet, 1_080).is_empty());

        let loud = ActivityFacts {
            account_id: 2,
            active_minutes: 1_200,
            peak_minute: 900,
            refusals: 30_000,
            hotkey_uses_772: 4,
            even_use_minutes: 45,
            talk_gaps: 400,
            talk_gap_sum_ms: 400.0 * 20_000.0,
            talk_gap_sumsq_ms: 400.0 * 20_000.0 * 20_000.0,
        };
        let kinds: Vec<SignalKind> = activity_signals(&loud, 1_080)
            .iter()
            .map(|s| s.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                SignalKind::HotkeyWithoutHotkeys,
                SignalKind::PacketRate,
                SignalKind::ActiveTime,
                SignalKind::EvenUseTiming,
                SignalKind::EvenTalkTiming,
                SignalKind::Refusals
            ]
        );
    }

    #[test]
    fn one_way_gold_flags_both_sides_and_a_shared_address_flags_the_sender() {
        let flow = PairFlow {
            from_account: 10,
            to_account: 11,
            gold_sent: 500_000,
            gold_back: 0,
            items_back: 1,
            same_address: true,
        };
        let got: Vec<(i64, SignalKind)> = pair_signals(&flow)
            .iter()
            .map(|s| (s.account_id, s.kind))
            .collect();
        assert_eq!(
            got,
            vec![
                (10, SignalKind::OneWayGoldSent),
                (11, SignalKind::OneWayGoldReceived),
                (10, SignalKind::SameAddressTrade)
            ]
        );

        let fair = PairFlow {
            gold_back: 450_000,
            same_address: false,
            ..flow
        };
        assert!(pair_signals(&fair).is_empty());
    }
}
