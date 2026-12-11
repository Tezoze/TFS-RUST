//! Analytics inserts against a real MariaDB.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test analytics_rows -- --ignored`

use sqlx::Row;
use tfs_rust_db::analytics::{
    EconomySampleRow, GapSummary, GmCommandRow, GoldFlowRow, HealthSampleRow, ItemTransferRow,
    LoginFailureRow, LoginHistoryRow, OnlineSampleRow, PlayerActivityRow, SessionKind,
    TransferKind, insert_economy_samples, insert_gm_commands, insert_gold_flows,
    insert_health_samples, insert_item_transfers, insert_login_failures, insert_login_history,
    insert_online_samples, insert_player_activity,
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
        "DELETE FROM an_login_failures WHERE time = 77",
        "DELETE FROM an_player_activity WHERE player_id = 9201",
        "DELETE FROM an_gm_commands WHERE player_id = 9201",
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

    insert_login_failures(&pool, &[]).await.expect("empty");
    insert_login_failures(
        &pool,
        &[LoginFailureRow {
            time: 77,
            ip: 0x0100_007f,
            account_number: 123_456,
        }],
    )
    .await
    .expect("failures");
    let row = sqlx::query("SELECT ip, account_number FROM an_login_failures WHERE time = 77")
        .fetch_one(pool.inner())
        .await
        .expect("failure select");
    assert_eq!(row.get::<u32, _>("ip"), 0x0100_007f);
    assert_eq!(row.get::<u32, _>("account_number"), 123_456);

    insert_player_activity(&pool, &[]).await.expect("empty");
    insert_player_activity(
        &pool,
        &[PlayerActivityRow {
            time: 120,
            account_id: 55,
            player_id: PLAYER,
            walk_packets: 90,
            use_packets: 12,
            talk_packets: 3,
            other_packets: 40,
            refusals: 7,
            hotkey_uses_772: 2,
            pos_x: 32_369,
            pos_y: 32_241,
            pos_z: 7,
            use_gaps: GapSummary {
                count: 11,
                sum_ms: 22_000,
                sumsq_ms: 44_000_100,
                min_ms: 1_990,
            },
            talk_gaps: GapSummary {
                count: 2,
                sum_ms: 5_000_000_000,
                sumsq_ms: 9_000_000_000_000,
                min_ms: 400,
            },
            exp_gained: 12_500,
            level: 41,
        }],
    )
    .await
    .expect("activity");
    let row = sqlx::query(
        "SELECT time, account_id, walk_packets, use_packets, talk_packets, other_packets, \
                refusals, hotkey_uses_772, pos_x, pos_y, pos_z, use_gaps, use_gap_sum_ms, \
                use_gap_sumsq_ms, use_gap_min_ms, talk_gaps, talk_gap_sum_ms, talk_gap_sumsq_ms, \
                talk_gap_min_ms, exp_gained, level FROM an_player_activity WHERE player_id = 9201",
    )
    .fetch_one(pool.inner())
    .await
    .expect("activity select");
    assert_eq!(row.get::<i64, _>("time"), 120);
    assert_eq!(row.get::<u32, _>("account_id"), 55);
    assert_eq!(row.get::<u32, _>("walk_packets"), 90);
    assert_eq!(row.get::<u32, _>("use_packets"), 12);
    assert_eq!(row.get::<u32, _>("talk_packets"), 3);
    assert_eq!(row.get::<u32, _>("other_packets"), 40);
    assert_eq!(row.get::<u32, _>("refusals"), 7);
    assert_eq!(row.get::<u32, _>("hotkey_uses_772"), 2);
    assert_eq!(row.get::<u16, _>("pos_x"), 32_369);
    assert_eq!(row.get::<u16, _>("pos_y"), 32_241);
    assert_eq!(row.get::<u8, _>("pos_z"), 7);
    assert_eq!(row.get::<u32, _>("use_gaps"), 11);
    assert_eq!(row.get::<u64, _>("use_gap_sum_ms"), 22_000);
    assert_eq!(row.get::<u64, _>("use_gap_sumsq_ms"), 44_000_100);
    assert_eq!(row.get::<u32, _>("use_gap_min_ms"), 1_990);
    assert_eq!(row.get::<u32, _>("talk_gaps"), 2);
    assert_eq!(row.get::<u64, _>("talk_gap_sum_ms"), 5_000_000_000);
    assert_eq!(row.get::<u64, _>("talk_gap_sumsq_ms"), 9_000_000_000_000);
    assert_eq!(row.get::<u32, _>("talk_gap_min_ms"), 400);
    assert_eq!(row.get::<u64, _>("exp_gained"), 12_500);
    assert_eq!(row.get::<i32, _>("level"), 41);

    insert_gm_commands(&pool, &[]).await.expect("empty");
    insert_gm_commands(
        &pool,
        &[GmCommandRow::new(130, 55, PLAYER, 6, "/i 3031, 100")],
    )
    .await
    .expect("gm commands");
    let row = sqlx::query(
        "SELECT time, account_id, group_id, command FROM an_gm_commands WHERE player_id = 9201",
    )
    .fetch_one(pool.inner())
    .await
    .expect("gm select");
    assert_eq!(row.get::<i64, _>("time"), 130);
    assert_eq!(row.get::<u32, _>("account_id"), 55);
    assert_eq!(row.get::<u16, _>("group_id"), 6);
    assert_eq!(row.get::<String, _>("command"), "/i 3031, 100");
    pruning_deletes_only_rows_older_than_the_cutoff_in_chunks(&pool).await;
}

/// Part of the test above, so both share one migrated database.
async fn pruning_deletes_only_rows_older_than_the_cutoff_in_chunks(pool: &DbPool) {
    use tfs_rust_db::analytics::{PrunedTable, prune_older_than};

    sqlx::query("DELETE FROM an_login_failures WHERE account_number = 9202")
        .execute(pool.inner())
        .await
        .expect("clean");
    let rows: Vec<LoginFailureRow> = (0..5)
        .map(|i| LoginFailureRow {
            time: 10 + i,
            ip: 1,
            account_number: 9202,
        })
        .collect();
    insert_login_failures(pool, &rows).await.expect("insert");

    // Rows at 10, 11 and 12 are older than 13; two go first, then the last one.
    let table = PrunedTable::LoginFailures;
    assert_eq!(
        prune_older_than(pool, table, 13, 2).await.expect("prune"),
        2
    );
    assert_eq!(
        prune_older_than(pool, table, 13, 2).await.expect("prune"),
        1
    );
    assert_eq!(
        prune_older_than(pool, table, 13, 2).await.expect("prune"),
        0
    );
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM an_login_failures WHERE account_number = 9202")
            .fetch_one(pool.inner())
            .await
            .expect("count");
    assert_eq!(left, 2);
}
