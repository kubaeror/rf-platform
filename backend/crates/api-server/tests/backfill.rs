//! State-history backfill tests.
//!
//! These tests need a live PostGIS database. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p api-server --test backfill -- --ignored
//! ```

use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::admin::backfill::{BackfillCounts, backfill_state_history};
use watchdog_bot::{Config, run_matcher};

const ROW_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

type StationStateRow = (Uuid, NaiveDate, String, Option<String>, String, Option<i32>);

fn date(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("test date is valid")
}

async fn insert_station(tx: &mut Transaction<'_, Postgres>, business_key: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, station_name, \
             station_kind, network_type, location, location_name, location_precision, \
             teryt_code, coverage_radius_km, callsign, status, valid_from, valid_to, \
             data_quality, occurrence_count, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', 'RRL/1/2020', 'Alpha', 'FB', 'FM', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', 'EXACT', '146501', 5.0, 'SP5ABC', 'ACTIVE', \
             '2026-01-01', '2027-01-01', 'HIGH', 1, \
             '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $2\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(ROW_HASH)
    .fetch_one(&mut **tx)
    .await
    .expect("station is inserted")
}

async fn insert_channel(tx: &mut Transaction<'_, Postgres>, station_id: Uuid, channel_key: &str) {
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
             modulation, is_digital, modulation_source, erp_dbw, channel_role, status, \
             valid_from, valid_to, row_hash\
         ) VALUES (\
             $1, $2, 448687500, 448687500, 12500, '11K0F3E', 'FM', false, 'SOURCE', \
             10.0, 'TX', 'ACTIVE', '2026-01-01', '2027-01-01', $3\
         )",
    )
    .bind(station_id)
    .bind(channel_key)
    .bind(ROW_HASH)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
}

async fn insert_history(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    snapshot_date: NaiveDate,
    action: &str,
    after: &Value,
) {
    sqlx::query(
        "INSERT INTO station_history (station_id, snapshot_date, action, before, after, diff) \
         VALUES ($1, $2, $3::change_action, NULL, $4, '{}'::jsonb)",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(action)
    .bind(after)
    .execute(&mut **tx)
    .await
    .expect("station history is inserted");
}

async fn insert_watchdog(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    event_types: &[&str],
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO watchdogs \
             (user_id, name, channel_type, target_endpoint, center_point, \
              radius_meters, event_types) \
         VALUES ($1, 'Backfill watchdog', 'DISCORD_WEBHOOK', $2, \
                 ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
                 50000, $3) \
         RETURNING id",
    )
    .bind(user_id)
    .bind("https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_123456")
    .bind(
        event_types
            .iter()
            .map(|event_type| (*event_type).to_string())
            .collect::<Vec<_>>(),
    )
    .fetch_one(&mut **tx)
    .await
    .expect("watchdog is inserted")
}

async fn insert_network_site(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    last_seen: Option<NaiveDate>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO network_sites (\
             business_key, source_type, source_record_id, permit_number, network_type, \
             band_min_hz, band_max_hz, center_hz, site_ref, location, location_name, \
             teryt_code, status, valid_from, valid_to, last_seen_snapshot, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'GSM', 'GSM/1', 'GSM/1/2020', 'GSM', 880000000, 915000000, 897500000, \
             'SITE-1', ST_SetSRID(ST_MakePoint(21.0, 52.1), 4326)::geography, \
             'Warszawa', '146501', 'ACTIVE', '2026-01-01', '2027-01-01', $2, \
             '1075', 'gsm.xlsx', 'https://example.test/gsm.xlsx', 'CC BY 4.0', now(), $3\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(last_seen)
    .bind(ROW_HASH)
    .fetch_one(&mut **tx)
    .await
    .expect("network site is inserted")
}

type StationMetadata = (
    Option<NaiveDate>,
    Option<NaiveDate>,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
);

async fn station_metadata_rows(pool: &PgPool) -> Vec<StationMetadata> {
    sqlx::query_as(
        "SELECT first_seen_snapshot, last_seen_snapshot, last_confirmed_at, \
                source_dataset, source_file, source_url, source_license, retrieved_at \
         FROM station_state_history ORDER BY snapshot_date, id",
    )
    .fetch_all(pool)
    .await
    .expect("station metadata is readable")
}

fn channel_json(channel_key: &str, status: &str) -> Value {
    json!({
        "channel_key": channel_key,
        "freq_tx_hz": 448_687_500,
        "freq_rx_hz": 448_687_500,
        "bandwidth_hz": 12_500,
        "emission_code": "11K0F3E",
        "modulation": "FM",
        "is_digital": false,
        "modulation_source": "SOURCE",
        "erp_dbw": 10.0,
        "erp_watts": null,
        "eirp_dbm": null,
        "antenna_height_agl": null,
        "azimuth_deg": null,
        "elevation_deg": null,
        "antenna_gain_db": null,
        "polarization": null,
        "channel_role": "TX",
        "status": status,
        "valid_from": "2026-01-01",
        "valid_to": "2027-01-01",
    })
}

fn station_after(
    business_key: &str,
    station_name: &str,
    status: &str,
    channels: Vec<Value>,
) -> Value {
    json!({
        "business_key": business_key,
        "source_type": "RRL",
        "source_record_id": "RRL/1",
        "permit_number": "RRL/1/2020",
        "permit_status": "ACTIVE",
        "operator_name": "Operator A",
        "station_name": station_name,
        "station_kind": "FB",
        "network_type": "FM",
        "location": {"lat": 52.2297, "lon": 21.0122},
        "location_name": "Warszawa",
        "location_precision": "EXACT",
        "teryt_code": "146501",
        "coverage_radius_km": 5.0,
        "point_b_location": null,
        "link_group_key": null,
        "link_length_km": null,
        "link_bearing_deg": null,
        "callsign": "SP5ABC",
        "status": status,
        "valid_from": "2026-01-01",
        "valid_to": "2027-01-01",
        "data_quality": "HIGH",
        "occurrence_count": 1,
        "channels": channels,
    })
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_rebuilds_state_history_idempotently(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let operator_id: i32 = sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ($1, $2) RETURNING id",
    )
    .bind("Operator A")
    .bind("operator a")
    .fetch_one(&mut *tx)
    .await
    .expect("operator is inserted");
    let station_id = insert_station(&mut tx, "station-a").await;
    insert_channel(&mut tx, station_id, "chan-a").await;
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-01"),
        "CREATED",
        &station_after(
            "station-a",
            "Alpha",
            "ACTIVE",
            vec![channel_json("chan-a", "ACTIVE")],
        ),
    )
    .await;
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-15"),
        "MODIFIED",
        &station_after(
            "station-a",
            "Beta",
            "EXPIRED",
            vec![
                channel_json("chan-a", "EXPIRED"),
                channel_json("chan-b", "ACTIVE"),
            ],
        ),
    )
    .await;
    let site_id = insert_network_site(&mut tx, "site-a", Some(date("2026-10-01"))).await;
    tx.commit().await.expect("transaction commits");

    let counts = backfill_state_history(&pool)
        .await
        .expect("backfill succeeds");
    assert_eq!(
        counts,
        BackfillCounts {
            stations: 2,
            channels: 3,
            network_sites: 1,
        }
    );

    let station_rows: Vec<StationStateRow> = sqlx::query_as(
        "SELECT station_id, snapshot_date, business_key::text, station_name, status::text, \
                    operator_id \
             FROM station_state_history ORDER BY snapshot_date, id",
    )
    .fetch_all(&pool)
    .await
    .expect("station state history is readable");
    assert_eq!(
        station_rows.len(),
        2,
        "one state row per station history row"
    );
    assert_eq!(station_rows[0].0, station_id);
    assert_eq!(station_rows[0].1, date("2026-09-01"));
    assert_eq!(station_rows[0].2, "station-a");
    assert_eq!(station_rows[0].3.as_deref(), Some("Alpha"));
    assert_eq!(station_rows[0].4, "ACTIVE");
    assert_eq!(station_rows[0].5, Some(operator_id));
    assert_eq!(station_rows[1].0, station_id);
    assert_eq!(station_rows[1].1, date("2026-09-15"));
    assert_eq!(station_rows[1].3.as_deref(), Some("Beta"));
    assert_eq!(station_rows[1].4, "EXPIRED");
    assert_eq!(station_rows[1].5, Some(operator_id));

    let (lat, lon): (f64, f64) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8 \
         FROM station_state_history ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("station state location is readable");
    assert!((lat - 52.2297).abs() < 1e-6);
    assert!((lon - 21.0122).abs() < 1e-6);

    let channel_rows: Vec<(Uuid, NaiveDate, String, i64)> = sqlx::query_as(
        "SELECT station_id, snapshot_date, channel_key::text, freq_tx_hz \
         FROM station_channel_state_history ORDER BY snapshot_date, id",
    )
    .fetch_all(&pool)
    .await
    .expect("channel state history is readable");
    assert_eq!(
        channel_rows.len(),
        3,
        "one row per channel in each history row"
    );
    assert_eq!(
        channel_rows
            .iter()
            .map(|(station_id, snapshot_date, channel_key, freq_tx_hz)| {
                (
                    *station_id,
                    *snapshot_date,
                    channel_key.as_str(),
                    *freq_tx_hz,
                )
            })
            .collect::<Vec<_>>(),
        vec![
            (station_id, date("2026-09-01"), "chan-a", 448_687_500),
            (station_id, date("2026-09-15"), "chan-a", 448_687_500),
            (station_id, date("2026-09-15"), "chan-b", 448_687_500),
        ]
    );

    let site_rows: Vec<(Uuid, NaiveDate, String)> = sqlx::query_as(
        "SELECT site_id, snapshot_date, business_key::text \
         FROM network_site_state_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("network site state history is readable");
    assert_eq!(site_rows.len(), 1);
    assert_eq!(site_rows[0].0, site_id);
    assert_eq!(site_rows[0].1, date("2026-10-01"));
    assert_eq!(site_rows[0].2, "site-a");

    let second = backfill_state_history(&pool)
        .await
        .expect("second backfill succeeds");
    assert_eq!(second, counts, "counts are stable across runs");

    let (station_count, channel_count, site_count): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM station_state_history), \
                (SELECT count(*) FROM station_channel_state_history), \
                (SELECT count(*) FROM network_site_state_history)",
    )
    .fetch_one(&pool)
    .await
    .expect("state history counts are readable");
    assert_eq!(
        (station_count, channel_count, site_count),
        (2, 3, 1),
        "a second backfill does not duplicate rows"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_preserves_provenance_and_seen_metadata(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let station_id = insert_station(&mut tx, "station-metadata").await;
    insert_channel(&mut tx, station_id, "chan-a").await;

    let mut channel = channel_json("chan-a", "ACTIVE");
    channel["last_seen_snapshot"] = json!("2026-09-12");

    let mut created = station_after("station-metadata", "Alpha", "ACTIVE", vec![channel]);
    created["first_seen_snapshot"] = json!("2026-08-01");
    created["last_seen_snapshot"] = json!("2026-09-12");
    created["last_confirmed_at"] = json!("2026-09-12T06:30:00Z");
    created["source_dataset"] = json!("1070");
    created["source_file"] = json!("rrl.xlsx");
    created["source_url"] = json!("https://example.test/rrl.xlsx");
    created["source_license"] = json!("CC BY 4.0");
    created["retrieved_at"] = json!("2026-09-12T07:00:00+00:00");
    insert_history(&mut tx, station_id, date("2026-09-12"), "CREATED", &created).await;

    // A later modification keeps the original first-seen date. This mirrors
    // the producer, which reads the persisted row for update history.
    let mut modified_channel = channel_json("chan-a", "ACTIVE");
    modified_channel["last_seen_snapshot"] = json!("2026-09-20");
    let mut modified = station_after(
        "station-metadata",
        "Alpha renamed",
        "ACTIVE",
        vec![modified_channel],
    );
    modified["first_seen_snapshot"] = json!("2026-08-01");
    modified["last_seen_snapshot"] = json!("2026-09-20");
    modified["last_confirmed_at"] = json!("2026-09-20T06:30:00Z");
    modified["source_dataset"] = json!("1070");
    modified["source_file"] = json!("rrl.xlsx");
    modified["source_url"] = json!("https://example.test/rrl.xlsx");
    modified["source_license"] = json!("CC BY 4.0");
    modified["retrieved_at"] = json!("2026-09-20T07:00:00+00:00");
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-20"),
        "MODIFIED",
        &modified,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let counts = backfill_state_history(&pool)
        .await
        .expect("backfill succeeds");
    assert_eq!(counts.stations, 2);
    assert_eq!(counts.channels, 2);

    let expected_confirmed = "2026-09-12T06:30:00Z"
        .parse::<DateTime<Utc>>()
        .expect("test timestamp is valid");
    let expected_retrieved = "2026-09-12T07:00:00Z"
        .parse::<DateTime<Utc>>()
        .expect("test timestamp is valid");

    let station_rows = station_metadata_rows(&pool).await;
    assert_eq!(station_rows.len(), 2);
    assert_eq!(station_rows[0].0, Some(date("2026-08-01")));
    assert_eq!(station_rows[0].1, Some(date("2026-09-12")));
    assert_eq!(station_rows[0].2, Some(expected_confirmed));
    assert_eq!(station_rows[0].3.as_deref(), Some("1070"));
    assert_eq!(station_rows[0].4.as_deref(), Some("rrl.xlsx"));
    assert_eq!(
        station_rows[0].5.as_deref(),
        Some("https://example.test/rrl.xlsx")
    );
    assert_eq!(station_rows[0].6.as_deref(), Some("CC BY 4.0"));
    assert_eq!(station_rows[0].7, Some(expected_retrieved));

    assert_eq!(
        station_rows[1].0,
        Some(date("2026-08-01")),
        "a modified row keeps the original first-seen date"
    );
    assert_eq!(station_rows[1].1, Some(date("2026-09-20")));
    assert_eq!(
        station_rows[1].2,
        Some(
            "2026-09-20T06:30:00Z"
                .parse::<DateTime<Utc>>()
                .expect("test timestamp is valid")
        )
    );

    let channel_last_seen: Vec<Option<NaiveDate>> = sqlx::query_scalar(
        "SELECT last_seen_snapshot FROM station_channel_state_history \
         ORDER BY snapshot_date, id",
    )
    .fetch_all(&pool)
    .await
    .expect("channel last-seen metadata is readable");
    assert_eq!(
        channel_last_seen,
        vec![Some(date("2026-09-12")), Some(date("2026-09-20"))]
    );

    // A second rebuild must recover the same metadata, not drop it.
    backfill_state_history(&pool)
        .await
        .expect("second backfill succeeds");
    let rebuilt_rows = station_metadata_rows(&pool).await;
    assert_eq!(rebuilt_rows.len(), 2);
    assert_eq!(rebuilt_rows[0].0, Some(date("2026-08-01")));
    assert_eq!(rebuilt_rows[1].0, Some(date("2026-08-01")));
    assert_eq!(rebuilt_rows[1].1, Some(date("2026-09-20")));
    assert_eq!(rebuilt_rows[1].3.as_deref(), Some("1070"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_older_history_without_metadata_leaves_nulls(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let station_id = insert_station(&mut tx, "station-legacy").await;
    insert_channel(&mut tx, station_id, "chan-a").await;

    // Payloads written before the producer carried provenance and first/last
    // seen fields have none of these keys.
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-01"),
        "CREATED",
        &station_after(
            "station-legacy",
            "Alpha",
            "ACTIVE",
            vec![channel_json("chan-a", "ACTIVE")],
        ),
    )
    .await;
    tx.commit().await.expect("transaction commits");

    backfill_state_history(&pool)
        .await
        .expect("backfill succeeds for an older payload");

    let station_rows = station_metadata_rows(&pool).await;
    assert_eq!(station_rows.len(), 1);
    assert_eq!(
        station_rows[0],
        (None, None, None, None, None, None, None, None)
    );

    let channel_last_seen: Option<NaiveDate> =
        sqlx::query_scalar("SELECT last_seen_snapshot FROM station_channel_state_history")
            .fetch_one(&pool)
            .await
            .expect("channel last-seen metadata is readable");
    assert_eq!(channel_last_seen, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_rejects_non_array_channels(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let station_id = insert_station(&mut tx, "station-bad-channels").await;
    let mut after = station_after(
        "station-bad-channels",
        "Alpha",
        "ACTIVE",
        vec![channel_json("chan-a", "ACTIVE")],
    );
    after["channels"] = json!({"unexpected": "shape"});
    insert_history(&mut tx, station_id, date("2026-09-01"), "CREATED", &after).await;
    tx.commit().await.expect("transaction commits");

    let error = backfill_state_history(&pool)
        .await
        .expect_err("a non-array channels payload is rejected");
    assert_eq!(
        error.to_string(),
        "state history backfill failed: invalid station history payload"
    );

    // The failed run must not leave a partially rebuilt derived table behind.
    let station_count: i64 = sqlx::query_scalar("SELECT count(*) FROM station_state_history")
        .fetch_one(&pool)
        .await
        .expect("station state history is readable");
    assert_eq!(
        station_count, 1,
        "the failed backfill rolls back to the trigger-created state row"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_advances_the_channel_cursor_past_rebuilt_history(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let station_id = insert_station(&mut tx, "station-backfill-cursor").await;
    insert_channel(&mut tx, station_id, "chan-a").await;
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-01"),
        "CREATED",
        &station_after(
            "station-backfill-cursor",
            "Alpha",
            "ACTIVE",
            vec![channel_json("chan-a", "ACTIVE")],
        ),
    )
    .await;
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-15"),
        "MODIFIED",
        &station_after(
            "station-backfill-cursor",
            "Beta",
            "ACTIVE",
            vec![
                channel_json("chan-a", "EXPIRED"),
                channel_json("chan-b", "ACTIVE"),
            ],
        ),
    )
    .await;
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash) \
         VALUES ('backfill-cursor', 'test-hash') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .expect("user is inserted");
    let _watchdog_id = insert_watchdog(&mut tx, user_id, &["CHANNEL_NEW", "CHANNEL_CHANGED"]).await;
    tx.commit().await.expect("transaction commits");

    // Emulate a live matcher that has already consumed the trigger-created
    // channel row. The backfill rebuilds the table with ids above this cursor
    // because TRUNCATE keeps the identity sequence.
    sqlx::query(
        "UPDATE alert_scan_state \
         SET last_id = (SELECT COALESCE(MAX(id), 0) FROM station_channel_state_history) \
         WHERE stream = 'station_channel_state_history'",
    )
    .execute(&pool)
    .await
    .expect("channel cursor is seeded");
    sqlx::query(
        "UPDATE alert_scan_state \
         SET last_id = (SELECT COALESCE(MAX(id), 0) FROM station_history) \
         WHERE stream = 'station_history'",
    )
    .execute(&pool)
    .await
    .expect("station cursor is seeded");

    let previous_cursor: i64 = sqlx::query_scalar(
        "SELECT last_id FROM alert_scan_state \
         WHERE stream = 'station_channel_state_history'",
    )
    .fetch_one(&pool)
    .await
    .expect("channel cursor is readable");

    let counts = backfill_state_history(&pool)
        .await
        .expect("backfill succeeds");
    assert_eq!(counts.channels, 3);

    let (channel_cursor, channel_max): (i64, i64) = sqlx::query_as(
        "SELECT \
             (SELECT last_id FROM alert_scan_state \
              WHERE stream = 'station_channel_state_history'), \
             (SELECT COALESCE(MAX(id), 0) FROM station_channel_state_history)",
    )
    .fetch_one(&pool)
    .await
    .expect("channel cursor and max are readable");
    assert!(
        channel_max > previous_cursor,
        "the rebuilt rows must exercise the identity sequence gap"
    );
    assert_eq!(
        channel_cursor, channel_max,
        "the backfill must move the channel cursor past every rebuilt row"
    );

    let config = Config::from_lookup(|_| None).expect("default config");
    let inserted = run_matcher(&pool, &config)
        .await
        .expect("matcher pass succeeds");
    assert_eq!(
        inserted, 0,
        "a state-history backfill must not replay channel history as alerts"
    );

    let alert_count: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events")
        .fetch_one(&pool)
        .await
        .expect("alert event count is readable");
    assert_eq!(
        alert_count, 0,
        "the backfill must not fill the alert outbox"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backfill_locks_the_channel_scan_state_before_truncating(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let station_id = insert_station(&mut tx, "station-lock-order").await;
    insert_channel(&mut tx, station_id, "chan-a").await;
    insert_history(
        &mut tx,
        station_id,
        date("2026-09-01"),
        "CREATED",
        &station_after(
            "station-lock-order",
            "Alpha",
            "ACTIVE",
            vec![channel_json("chan-a", "ACTIVE")],
        ),
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM station_channel_state_history")
        .fetch_one(&pool)
        .await
        .expect("channel history count is readable");
    assert!(before > 0, "the trigger must seed a channel state row");

    // Simulate the matcher: lock the scan-state row, then read the channel
    // history. The backfill must wait for this row lock before truncating;
    // otherwise the table lock and the row lock would deadlock.
    let mut holder = pool.begin().await.expect("holder transaction starts");
    sqlx::query("SELECT last_id FROM alert_scan_state WHERE stream = $1 FOR UPDATE")
        .bind("station_channel_state_history")
        .execute(&mut *holder)
        .await
        .expect("channel scan state is locked");

    let backfill_pool = pool.clone();
    let backfill = tokio::spawn(async move { backfill_state_history(&backfill_pool).await });

    let mut waiting = false;
    for _ in 0..250 {
        waiting = sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT 1 FROM pg_stat_activity \
                 WHERE datname = current_database() \
                   AND wait_event_type = 'Lock' \
                   AND query LIKE '%alert_scan_state%' \
             )",
        )
        .fetch_one(&pool)
        .await
        .expect("server activity is readable");
        if waiting {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        waiting,
        "the backfill must block on the channel scan-state row"
    );

    let while_locked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM station_channel_state_history")
            .fetch_one(&mut *holder)
            .await
            .expect("channel history is readable while holding the scan-state lock");
    assert_eq!(
        while_locked, before,
        "the backfill must not truncate before acquiring the scan-state row lock"
    );

    holder.commit().await.expect("holder transaction commits");
    let counts = tokio::time::timeout(Duration::from_secs(15), backfill)
        .await
        .expect("the backfill finishes once the scan-state lock is released")
        .expect("the backfill task does not panic")
        .expect("the backfill succeeds");
    assert_eq!(counts.channels, 1);

    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM station_channel_state_history")
        .fetch_one(&pool)
        .await
        .expect("rebuilt channel history count is readable");
    assert_eq!(after, 1, "the backfill rebuilds the channel state row");
}
