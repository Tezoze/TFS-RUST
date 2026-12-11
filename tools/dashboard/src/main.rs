//! Operator analytics dashboard for TFS Rust.
//!
//! A separate program: it only reads the `an_*` tables the game server's analytics writer
//! fills, so a slow page or a crash here cannot touch the game. It never bans, kicks or
//! changes game data. Its only writes are its own daily gold and item census and deleting
//! old health samples.
//!
//! Environment:
//! - `DATABASE_URL` (required): the game database, e.g. `mysql://user:pass@127.0.0.1/tfs`.
//! - `TFS_DASH_PASSWORD` (required): the sign-in password (any user name).
//! - `TFS_DASH_ADDR` (default `127.0.0.1:8088`): where to listen. Keep it on localhost
//!   behind a tunnel or a TLS reverse proxy; Basic sign-in over plain HTTP is readable.
//! - `TFS_DASH_UTC_OFFSET_MINUTES` (default `0`): time zone for "today" and per-day tables.
//! - `TFS_DASH_HEALTH_RETENTION_DAYS` (default `30`, `0` keeps everything).
//! - `TFS_DASH_MAP_DIR` (optional): pictures of the map from `tfs-map-render`, drawn under
//!   the heat map on the World page.

mod alerts;
mod auth;
mod census;
mod chart;
mod detect;
mod heatmap;
mod html;
mod map_pictures;
mod pages;
mod pages_alerts;
mod pages_economy;
mod pages_security;
mod pages_suspects;
mod pages_world;
mod queries;
mod queries_alerts;
mod queries_economy;
mod queries_security;
mod queries_suspects;
mod queries_world;

use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::routing::get;
use sqlx::mysql::{MySqlPool, MySqlPoolOptions};

#[derive(Clone)]
pub struct AppState {
    pub db: MySqlPool,
    pub password: std::sync::Arc<str>,
    pub utc_offset_secs: i64,
    /// Whether alerts are also posted to a webhook (the URL itself stays out of the state).
    pub alert_webhook_set: bool,
    /// Map pictures for the heat map, when `TFS_DASH_MAP_DIR` is set.
    pub map_pictures: Option<std::sync::Arc<map_pictures::MapPictures>>,
}

fn env_i64(key: &str, default: i64) -> anyhow::Result<i64> {
    match std::env::var(key) {
        Ok(text) => text
            .trim()
            .parse()
            .with_context(|| format!("{key} must be a whole number")),
        Err(_) => Ok(default),
    }
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(pages::overview))
        .route("/population", get(pages::population))
        .route("/health", get(pages::health))
        .route("/logins", get(pages::logins))
        .route("/economy", get(pages_economy::economy))
        .route("/items", get(pages_economy::items))
        .route("/trades", get(pages_economy::trades))
        .route("/world", get(pages_world::world))
        .route("/map/{floor}", get(map_pictures::floor_png))
        .route("/progress", get(pages_world::progress))
        .route("/alerts", get(pages_alerts::alerts))
        .route("/suspects", get(pages_suspects::suspects))
        .route("/security", get(pages_security::security))
        .route("/activity", get(pages_security::activity))
        .route("/gm", get(pages_security::gm_log))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_password,
        ))
        .with_state(state)
}

/// Hourly upkeep: take the daily gold and item census when it is due, and delete health
/// samples older than the retention (`retention_days` 0 keeps them).
async fn upkeep_loop(db: MySqlPool, retention_days: i64) {
    let mut tick = tokio::time::interval(Duration::from_secs(3_600));
    loop {
        tick.tick().await;
        let now = pages::unix_now();
        match census::last_census_time(&db).await {
            Ok(last) if last.is_none_or(|t| now - t >= census::CENSUS_INTERVAL_SECS) => {
                match census::take_census(&db, now).await {
                    Ok(()) => tracing::info!("gold and item census taken"),
                    Err(e) => tracing::warn!(error = %e, "census failed"),
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "reading the last census failed"),
        }
        match queries_world::take_kill_census(&db, now).await {
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "kill census failed"),
        }
        if retention_days <= 0 {
            continue;
        }
        if let Err(e) = queries_world::prune_kill_census(&db, now - retention_days * 86_400).await {
            tracing::warn!(error = %e, "pruning the kill census failed");
        }
        match queries::prune_health_samples(&db, now - retention_days * 86_400).await {
            Ok(0) => {}
            Ok(rows) => tracing::info!(rows, "pruned old health samples"),
            Err(e) => tracing::warn!(error = %e, "pruning health samples failed"),
        }
        match queries_security::prune_security_rows(&db, now - retention_days * 86_400).await {
            Ok(0) => {}
            Ok(rows) => tracing::info!(rows, "pruned old login failures and activity rows"),
            Err(e) => tracing::warn!(error = %e, "pruning security rows failed"),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL is not set")?;
    let password = std::env::var("TFS_DASH_PASSWORD").unwrap_or_default();
    anyhow::ensure!(
        password.len() >= 8,
        "TFS_DASH_PASSWORD must be set and at least 8 characters"
    );
    let addr = std::env::var("TFS_DASH_ADDR").unwrap_or_else(|_| "127.0.0.1:8088".into());
    let utc_offset_secs = env_i64("TFS_DASH_UTC_OFFSET_MINUTES", 0)? * 60;
    let retention_days = env_i64("TFS_DASH_HEALTH_RETENTION_DAYS", 30)?;

    let db = MySqlPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&database_url)
        .await
        .context("connect to the database")?;
    let webhook = match std::env::var("TFS_DASH_ALERT_WEBHOOK") {
        Ok(url) if !url.trim().is_empty() => Some(alerts::Webhook::new(url.trim())?),
        _ => None,
    };
    let alert_webhook_set = webhook.is_some();
    tokio::spawn(upkeep_loop(db.clone(), retention_days));
    tokio::spawn(alerts::alert_loop(db.clone(), webhook));

    let map_pictures = match std::env::var("TFS_DASH_MAP_DIR") {
        Ok(dir) if !dir.trim().is_empty() => {
            let pictures = map_pictures::MapPictures::load(std::path::Path::new(dir.trim()))
                .context("TFS_DASH_MAP_DIR")?;
            tracing::info!(floors = pictures.floor_count(), "map pictures loaded");
            Some(std::sync::Arc::new(pictures))
        }
        _ => None,
    };

    let state = AppState {
        db,
        map_pictures,
        password: password.into(),
        utc_offset_secs,
        alert_webhook_set,
    };
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("listen on {addr}"))?;
    tracing::info!(%addr, "dashboard listening");
    axum::serve(listener, router(state))
        .await
        .context("serve")?;
    Ok(())
}
