//! Analytics inserts against a real MariaDB.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test analytics_rows -- --ignored`

use sqlx::Row;
use tfs_rust_db::analytics::{
    EconomySampleRow, GoldFlowRow, HealthSampleRow, ItemTransferRow, LoginHistoryRow,
    OnlineSampleRow, SessionKind, TransferKind, insert_economy_samples, insert_gold_flows,
    insert_health_samples, insert_item_transfers, insert_login_history, insert_online_samples,
};
use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};

const PLAYER: u32 = 9_201;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn analytics_rows_are_stored_as_sent_and_samples_replace_by_time() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    for sql in [
        "DELETE FROM an_login_history WHERE player_id = 9201",
        "DELETE FROM an_online_samples WHERE time = 77",
        "DELETE FROM an_health_samples WHERE time = 77",
        "DELETE FROM an_gold_flows WHERE player_id = 9201",
        "DELETE FROM an_item_transfers WHERE from_player = 9201",
        "DELETE FROM an_economy_samples WHERE time = 77",
    ] {
        sqlx::query(sql).execute(pool.inner()).await.expect(sql);
    }

    let login = LoginHistoryRow {
        time: 1_000,
        kind: SessionKind::Login,
        account_id: 55,
        player_id: PLAYER,
        ip: 0xfeff_ff7f,
        level: 30,
        vocation: 4,
        client_os: 2,
        session_secs: None,
    };
    let logout = LoginHistoryRow {
        time: 1_600,
        kind: SessionKind::Logout,
        session_secs: Some(600),
        ..login
    };
    insert_login_history(&pool, &[]).await.expect("empty");
    insert_login_history(&pool, &[login, logout])
        .await
        .expect("login history");
    let rows = sqlx::query(
        "SELECT time, kind, account_id, ip, level, vocation, client_os, session_secs \
         FROM an_login_history WHERE player_id = 9201 ORDER BY id",
    )
    .fetch_all(pool.inner())
    .await
    .expect("select");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get::<i64, _>("time"), 1_000);
    assert_eq!(rows[0].get::<u8, _>("kind"), 0);
    assert_eq!(rows[0].get::<u32, _>("account_id"), 55);
    assert_eq!(rows[0].get::<u32, _>("ip"), 0xfeff_ff7f);
    assert_eq!(rows[0].get::<i32, _>("level"), 30);
    assert_eq!(rows[0].get::<i32, _>("vocation"), 4);
    assert_eq!(rows[0].get::<u16, _>("client_os"), 2);
    assert_eq!(rows[0].get::<Option<u32>, _>("session_secs"), None);
    assert_eq!(rows[1].get::<u8, _>("kind"), 1);
    assert_eq!(rows[1].get::<Option<u32>, _>("session_secs"), Some(600));

    insert_online_samples(
        &pool,
        &[OnlineSampleRow {
            time: 77,
            players: 3,
        }],
    )
    .await
    .expect("online");
    insert_online_samples(
        &pool,
        &[OnlineSampleRow {
            time: 77,
            players: 9,
        }],
    )
    .await
    .expect("online again");
    let players: u32 = sqlx::query("SELECT players FROM an_online_samples WHERE time = 77")
        .fetch_one(pool.inner())
        .await
        .expect("online select")
        .get("players");
    assert_eq!(players, 9);

    let health = HealthSampleRow {
        time: 77,
        window_secs: 10,
        players: 9,
        beats: 200,
        beat_lateness_ms_p50: 1,
        beat_lateness_ms_p99: 4,
        beat_lateness_ms_max: 8,
        beat_wall_ms_p99: 2,
        beat_wall_ms_max: 3,
        cmd_queue_depth_max: 5,
        cmd_age_ms_p99: 6,
        commands: 700,
        lua_callback_us_p99: 90,
        recv_bytes: 5_000_000_000,
        send_bytes: 6_000_000_000,
        events_dropped: 2,
    };
    insert_health_samples(&pool, &[health])
        .await
        .expect("health");
    let row = sqlx::query(
        "SELECT beats, beat_lateness_ms_max, recv_bytes, events_dropped \
         FROM an_health_samples WHERE time = 77",
    )
    .fetch_one(pool.inner())
    .await
    .expect("health select");
    assert_eq!(row.get::<u32, _>("beats"), 200);
    assert_eq!(row.get::<u32, _>("beat_lateness_ms_max"), 8);
    assert_eq!(row.get::<u64, _>("recv_bytes"), 5_000_000_000);
    assert_eq!(row.get::<u64, _>("events_dropped"), 2);

    insert_gold_flows(
        &pool,
        &[
            GoldFlowRow {
                time: 80,
                account_id: 55,
                player_id: PLAYER,
                amount: 1_250,
            },
            GoldFlowRow {
                time: 81,
                account_id: 55,
                player_id: PLAYER,
                amount: -3_000_000_000,
            },
        ],
    )
    .await
    .expect("gold flows");
    let net: i64 = sqlx::query(
        "SELECT CAST(SUM(amount) AS SIGNED) AS net FROM an_gold_flows WHERE player_id = 9201",
    )
    .fetch_one(pool.inner())
    .await
    .expect("gold select")
    .get("net");
    assert_eq!(net, 1_250 - 3_000_000_000);

    insert_item_transfers(
        &pool,
        &[ItemTransferRow {
            time: 82,
            kind: TransferKind::PlayerTrade,
            from_account: 55,
            from_player: PLAYER,
            to_account: 56,
            to_player: 9_202,
            item_type: 2_854,
            count: 1,
            contained_items: 20,
            coin_value: 12_345,
        }],
    )
    .await
    .expect("transfers");
    let row = sqlx::query(
        "SELECT kind, to_account, item_type, contained_items, coin_value \
         FROM an_item_transfers WHERE from_player = 9201",
    )
    .fetch_one(pool.inner())
    .await
    .expect("transfer select");
    assert_eq!(row.get::<u8, _>("kind"), 0);
    assert_eq!(row.get::<u32, _>("to_account"), 56);
    assert_eq!(row.get::<u16, _>("item_type"), 2_854);
    assert_eq!(row.get::<u32, _>("contained_items"), 20);
    assert_eq!(row.get::<u64, _>("coin_value"), 12_345);

    insert_economy_samples(
        &pool,
        &[EconomySampleRow {
            time: 77,
            loot_gold: 9_000,
        }],
    )
    .await
    .expect("economy");
    let loot: u64 = sqlx::query("SELECT loot_gold FROM an_economy_samples WHERE time = 77")
        .fetch_one(pool.inner())
        .await
        .expect("economy select")
        .get("loot_gold");
    assert_eq!(loot, 9_000);
}
