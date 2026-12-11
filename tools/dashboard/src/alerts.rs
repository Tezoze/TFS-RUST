//! Alerts: every few minutes the dashboard checks the recorded numbers and tells the
//! operator when something needs a look. An alert is a message, on the Alerts page and,
//! when a webhook is set, in a Discord channel. It never bans, kicks or changes anything.

use std::time::Duration;

use sqlx::mysql::MySqlPool;

use crate::detect::Suspect;
use crate::html::format_count;
use crate::queries_alerts::{self as q, HealthFacts};

/// Seconds between two checks.
pub const CHECK_INTERVAL_SECS: u64 = 300;
/// The checks look this far back for health and login numbers.
pub const WINDOW_SECS: i64 = 600;
/// One tick. A 99th-percentile lateness at or above it means ticks were being skipped.
pub const TICK_LATE_MS: i64 = 50;
/// No health sample for this long while the server was up in the last day: it may be down.
pub const SILENT_SECS: i64 = 300;
/// Failed logins in the window at or above this are a guessing attack.
pub const LOGIN_FAILURES_MIN: i64 = 100;
/// Accounts at or above this Suspects score (over 24 hours) raise an alert.
pub const SUSPECT_SCORE_MIN: u32 = 50;
/// Discord refuses a message longer than this many characters.
const DISCORD_CONTENT_MAX: usize = 2_000;
/// Longest message stored.
const MESSAGE_MAX: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    ServerSilent,
    TickLate,
    EventsDropped,
    LoginGuessing,
    Suspect,
    GoldLedger,
}

impl AlertKind {
    /// Stored in `an_alerts.kind`.
    pub fn key(self) -> &'static str {
        match self {
            Self::ServerSilent => "server_silent",
            Self::TickLate => "tick_late",
            Self::EventsDropped => "events_dropped",
            Self::LoginGuessing => "login_guessing",
            Self::Suspect => "suspect",
            Self::GoldLedger => "gold_ledger",
        }
    }

    pub fn label(key: &str) -> &'static str {
        match key {
            "server_silent" => "Server silent",
            "tick_late" => "Late ticks",
            "events_dropped" => "Analytics events dropped",
            "login_guessing" => "Login guessing",
            "suspect" => "Suspect account",
            "gold_ledger" => "Unexplained gold",
            _ => "Alert",
        }
    }

    /// The same kind and subject is not raised again within this many seconds.
    pub fn cooldown_secs(self) -> i64 {
        match self {
            Self::TickLate | Self::EventsDropped | Self::LoginGuessing => 3_600,
            Self::ServerSilent => 6 * 3_600,
            Self::Suspect => 24 * 3_600,
            // The subject is the census time, so each census is reported once.
            Self::GoldLedger => 365 * 86_400,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    pub subject: String,
    pub message: String,
}

fn alert(kind: AlertKind, subject: impl Into<String>, message: String) -> Alert {
    Alert {
        kind,
        subject: subject.into(),
        message: message.chars().take(MESSAGE_MAX).collect(),
    }
}

/// Alerts from the health samples of the last window.
pub fn health_alerts(now: i64, facts: &HealthFacts) -> Vec<Alert> {
    let mut out = Vec::new();
    match facts.last_sample {
        Some(last) if now - last >= SILENT_SECS && now - last < 86_400 => out.push(alert(
            AlertKind::ServerSilent,
            "server",
            format!(
                "No health sample from the game server for {} minutes. It may be down or analytics may be off.",
                (now - last) / 60
            ),
        )),
        _ => {}
    }
    if facts.lateness_p99_max >= TICK_LATE_MS {
        out.push(alert(
            AlertKind::TickLate,
            "server",
            format!(
                "Tick lateness reached {} ms at the 99th percentile in the last {} minutes (one tick is {TICK_LATE_MS} ms), with {} players online.",
                facts.lateness_p99_max,
                WINDOW_SECS / 60,
                facts.players_max
            ),
        ));
    }
    if facts.events_dropped > 0 {
        out.push(alert(
            AlertKind::EventsDropped,
            "server",
            format!(
                "{} analytics events were dropped in the last {} minutes because the writer could not keep up. The game is unaffected; the dashboard is missing rows.",
                format_count(facts.events_dropped),
                WINDOW_SECS / 60
            ),
        ));
    }
    out
}

/// The alert for a burst of failed logins, if there is one.
pub fn login_alert(failures: i64, addresses: i64) -> Option<Alert> {
    (failures >= LOGIN_FAILURES_MIN).then(|| {
        alert(
            AlertKind::LoginGuessing,
            "logins",
            format!(
                "{} failed logins from {} {} in the last {} minutes. See the Security page.",
                format_count(failures),
                format_count(addresses),
                if addresses == 1 {
                    "address"
                } else {
                    "addresses"
                },
                WINDOW_SECS / 60
            ),
        )
    })
}

/// One alert per account at or above [`SUSPECT_SCORE_MIN`], naming its strongest signals.
pub fn suspect_alerts(ranked: &[Suspect]) -> Vec<Alert> {
    ranked
        .iter()
        .filter(|s| s.score >= SUSPECT_SCORE_MIN)
        .map(|s| {
            let reasons: Vec<&str> = s.signals.iter().take(3).map(|x| x.kind.label()).collect();
            alert(
                AlertKind::Suspect,
                s.account_id.to_string(),
                format!(
                    "Account {} scores {} on the Suspects page: {}. Nothing was done to it.",
                    s.account_id,
                    s.score,
                    reasons.join("; ")
                ),
            )
        })
        .collect()
}

/// The alert for a census interval whose gold growth loot cannot explain.
pub fn gold_alert(census_time: i64, unexplained: i64, loot: i64) -> Option<Alert> {
    (unexplained > loot).then(|| {
        alert(
            AlertKind::GoldLedger,
            census_time.to_string(),
            format!(
                "Held gold grew by {} more than NPC trades explain, but monsters only carried {} in that time. See the gold ledger on the Economy page.",
                format_count(unexplained),
                format_count(loot)
            ),
        )
    })
}

/// Whether an alert last raised at `last` may be raised again at `now`.
pub fn is_due(last: Option<i64>, now: i64, cooldown_secs: i64) -> bool {
    last.is_none_or(|t| now - t >= cooldown_secs)
}

/// The JSON body a Discord webhook takes for `message`.
pub fn discord_body(message: &str) -> String {
    let content: String = format!("TFS Rust: {message}")
        .chars()
        .take(DISCORD_CONTENT_MAX)
        .collect();
    let mut out = String::from(r#"{"content":""#);
    for ch in content.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => out.push(' '),
            // Keep a name from pinging the channel.
            '@' => out.push_str("@\u{200b}"),
            c => out.push(c),
        }
    }
    out.push_str(r#"","allowed_mentions":{"parse":[]}}"#);
    out
}

/// Where alerts are posted. The URL is a secret: it is never logged or shown.
#[derive(Clone)]
pub struct Webhook {
    url: std::sync::Arc<str>,
    client: reqwest::Client,
}

impl Webhook {
    pub fn new(url: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(
            url.starts_with("https://") || url.starts_with("http://"),
            "TFS_DASH_ALERT_WEBHOOK must be an http(s) URL"
        );
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            url: url.into(),
            client,
        })
    }

    /// Post one message. `Err` carries a reason without the URL.
    pub async fn send(&self, message: &str) -> Result<(), String> {
        let response = self
            .client
            .post(&*self.url)
            .header("content-type", "application/json")
            .body(discord_body(message))
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("webhook answered {}", response.status()))
        }
    }
}

async fn gather(db: &MySqlPool, now: i64) -> Result<Vec<Alert>, sqlx::Error> {
    let mut alerts = health_alerts(now, &q::health_facts(db, now - WINDOW_SECS).await?);
    let (failures, addresses) = q::login_failures(db, now - WINDOW_SECS).await?;
    alerts.extend(login_alert(failures, addresses));
    let signals = crate::pages_suspects::collect_signals(db, now - 86_400, 86_400).await?;
    alerts.extend(suspect_alerts(&crate::detect::rank(signals)));
    if let Some((census_time, unexplained, loot)) = q::latest_ledger(db).await? {
        alerts.extend(gold_alert(census_time, unexplained, loot));
    }
    Ok(alerts)
}

/// One round: work out the alerts, drop those still cooling down, store and send the rest.
/// Returns how many were raised.
pub async fn check_once(
    db: &MySqlPool,
    webhook: Option<&Webhook>,
    now: i64,
) -> Result<usize, sqlx::Error> {
    let mut raised = 0;
    for a in gather(db, now).await? {
        let last = q::last_raised(db, a.kind.key(), &a.subject).await?;
        if !is_due(last, now, a.kind.cooldown_secs()) {
            continue;
        }
        let delivered = match webhook {
            None => 0u8,
            Some(hook) => match hook.send(&a.message).await {
                Ok(()) => 1,
                Err(reason) => {
                    tracing::warn!(kind = a.kind.key(), %reason, "alert webhook failed");
                    2
                }
            },
        };
        q::insert_alert(db, now, a.kind.key(), &a.subject, &a.message, delivered).await?;
        raised += 1;
    }
    Ok(raised)
}

/// Check forever, every [`CHECK_INTERVAL_SECS`].
pub async fn alert_loop(db: MySqlPool, webhook: Option<Webhook>) {
    let mut tick = tokio::time::interval(Duration::from_secs(CHECK_INTERVAL_SECS));
    loop {
        tick.tick().await;
        match check_once(&db, webhook.as_ref(), crate::pages::unix_now()).await {
            Ok(0) => {}
            Ok(raised) => tracing::info!(raised, "alerts raised"),
            Err(e) => tracing::warn!(error = %e, "alert check failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{Signal, SignalKind, rank};

    fn quiet() -> HealthFacts {
        HealthFacts {
            last_sample: Some(1_000_000),
            lateness_p99_max: 4,
            players_max: 120,
            events_dropped: 0,
        }
    }

    #[test]
    fn a_healthy_server_raises_nothing() {
        assert!(health_alerts(1_000_030, &quiet()).is_empty());
        assert_eq!(login_alert(LOGIN_FAILURES_MIN - 1, 3), None);
        assert_eq!(gold_alert(77, 500, 500), None);
    }

    #[test]
    fn late_ticks_dropped_events_and_silence_each_raise_their_alert() {
        let facts = HealthFacts {
            lateness_p99_max: 50,
            events_dropped: 12,
            ..quiet()
        };
        let kinds: Vec<AlertKind> = health_alerts(1_000_030, &facts)
            .iter()
            .map(|a| a.kind)
            .collect();
        assert_eq!(kinds, vec![AlertKind::TickLate, AlertKind::EventsDropped]);

        let silent = health_alerts(1_000_000 + SILENT_SECS, &quiet());
        assert_eq!(silent[0].kind, AlertKind::ServerSilent);
        // A server that has been off for more than a day is not news any more, and one
        // that never reported is not reported as silent.
        assert!(health_alerts(1_000_000 + 86_400, &quiet()).is_empty());
        let never = HealthFacts {
            last_sample: None,
            ..quiet()
        };
        assert!(health_alerts(1_000_000, &never).is_empty());
    }

    #[test]
    fn only_accounts_at_the_score_bar_alert_and_the_text_says_nothing_was_done() {
        let ranked = rank(vec![
            Signal {
                account_id: 9,
                kind: SignalKind::HotkeyWithoutHotkeys,
                detail: String::new(),
            },
            Signal {
                account_id: 4,
                kind: SignalKind::PacketRate,
                detail: String::new(),
            },
        ]);
        let alerts = suspect_alerts(&ranked);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].subject, "9");
        assert!(alerts[0].message.contains("Account 9 scores 50"));
        assert!(alerts[0].message.contains("Nothing was done to it."));
    }

    #[test]
    fn an_alert_waits_out_its_cooldown() {
        assert!(is_due(None, 5_000, 3_600));
        assert!(!is_due(Some(5_000), 5_000 + 3_599, 3_600));
        assert!(is_due(Some(5_000), 5_000 + 3_600, 3_600));
    }

    #[test]
    fn the_discord_body_is_escaped_json_that_cannot_ping_anyone() {
        let body = discord_body("say \"hi\" to @everyone\nback\\slash");
        assert_eq!(
            body,
            "{\"content\":\"TFS Rust: say \\\"hi\\\" to @\u{200b}everyone\\nback\\\\slash\",\"allowed_mentions\":{\"parse\":[]}}"
        );
        let long = discord_body(&"x".repeat(5_000));
        assert!(long.chars().count() < DISCORD_CONTENT_MAX + 60);
    }

    #[tokio::test]
    async fn the_webhook_posts_the_body_and_reports_a_refusal_without_the_url() {
        use axum::http::StatusCode;
        use axum::routing::post;
        use std::sync::{Arc, Mutex};

        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&seen);
        let app = axum::Router::new()
            .route(
                "/hook/secret-token",
                post(move |body: String| {
                    let sink = Arc::clone(&sink);
                    async move {
                        sink.lock().expect("lock").push(body);
                        StatusCode::NO_CONTENT
                    }
                }),
            )
            .route("/refuse", post(|| async { StatusCode::TOO_MANY_REQUESTS }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let hook = Webhook::new(&format!("http://{addr}/hook/secret-token")).expect("hook");
        hook.send("ticks are late").await.expect("accepted");
        assert_eq!(
            seen.lock().expect("lock").as_slice(),
            [discord_body("ticks are late")]
        );

        let refused = Webhook::new(&format!("http://{addr}/refuse")).expect("hook");
        let reason = refused.send("x").await.expect_err("refused");
        assert!(reason.contains("429"), "{reason}");
        assert!(
            !reason.contains("refuse"),
            "the URL stays out of the reason"
        );

        assert!(Webhook::new("discord.com/api/webhooks/1/abc").is_err());
    }
}
