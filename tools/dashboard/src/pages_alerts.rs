//! Alerts page: what the dashboard raised and whether the webhook took it.

use axum::extract::State;
use axum::response::Html;

use crate::AppState;
use crate::alerts::{
    AlertKind, CHECK_INTERVAL_SECS, LOGIN_FAILURES_MIN, SUSPECT_SCORE_MIN, TICK_LATE_MS,
    WINDOW_SECS,
};
use crate::html::{escape, format_count, page, stat_tile, time_tag};
use crate::pages::{PageResult, unix_now};
use crate::queries_alerts as q;

pub async fn alerts(State(state): State<AppState>) -> PageResult {
    let db = &state.db;
    let now = unix_now();
    let mut body = String::new();
    body.push_str(r#"<div class="tiles">"#);
    body.push_str(&stat_tile(
        "Alerts, last 24 hours",
        &format_count(q::alerts_since(db, now - 86_400).await?),
        "",
    ));
    body.push_str(&stat_tile(
        "Webhook",
        if state.alert_webhook_set { "On" } else { "Off" },
        if state.alert_webhook_set {
            "alerts are also posted to the webhook"
        } else {
            "set a webhook (see the README) to get them in Discord"
        },
    ));
    body.push_str("</div>");

    body.push_str(&format!(
        r#"<section class="card"><h2>Raised alerts</h2><p class="sub">Newest 200 first. The dashboard checks every {} minutes: a tick lateness of {TICK_LATE_MS} ms or more at the 99th percentile, no health sample for 5 minutes, dropped analytics events, {LOGIN_FAILURES_MIN} or more failed logins in {} minutes, an account reaching {SUSPECT_SCORE_MIN} points on the Suspects page, and held gold growing by more than monsters carried. The same alert is not repeated while it cools down. An alert is only a message; nothing is banned, kicked or changed.</p>"#,
        CHECK_INTERVAL_SECS / 60,
        WINDOW_SECS / 60,
    ));
    let stored = q::recent_alerts(db, 200).await?;
    if stored.is_empty() {
        body.push_str(r#"<p class="sub">No alerts yet.</p>"#);
    }
    for a in &stored {
        let delivered = match a.delivered {
            1 => "sent to the webhook",
            2 => r#"<span class="warn">webhook failed</span>"#,
            _ => "dashboard only",
        };
        body.push_str(&format!(
            r#"<div class="suspect"><div class="who"><strong>{}</strong> <span class="sub">{} · {delivered}</span></div><p class="alert-text">{}</p></div>"#,
            AlertKind::label(&a.kind),
            time_tag(a.time),
            escape(&a.message),
        ));
    }
    body.push_str("</section>");
    Ok(Html(page("Alerts", "/alerts", &body)))
}
