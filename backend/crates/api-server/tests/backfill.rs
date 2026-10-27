//! State-history backfill tests.
//!
//! These tests need a live PostGIS database. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p api-server --test backfill -- --ignored
//! ```

use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::admin::backfill::{BackfillCounts, backfill_state_history};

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
