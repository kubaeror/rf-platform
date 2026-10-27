//! State-history trigger tests.
//!
//! These tests need a live PostGIS database. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p api-server --test state_history -- --ignored
//! ```

use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

const ROW_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

type NetworkSiteStateRow = (Uuid, NaiveDate, String, Option<i64>, String, Option<String>);

fn date(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("test date is valid")
}

async fn insert_station(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    last_seen: Option<NaiveDate>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, station_name, \
             station_kind, network_type, location, location_name, location_precision, \
             teryt_code, coverage_radius_km, callsign, status, valid_from, valid_to, \
             first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', 'RRL/1/2020', 'Alpha', 'FB', 'FM', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', 'EXACT', '146501', 5.0, 'SP5ABC', 'ACTIVE', \
             '2026-01-01', '2027-01-01', $2, $2, 'HIGH', 1, \
             '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $3\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(last_seen)
    .bind(ROW_HASH)
    .fetch_one(&mut **tx)
    .await
    .expect("station is inserted")
}

async fn insert_channel(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    channel_key: &str,
    last_seen: Option<NaiveDate>,
) {
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
             modulation, is_digital, modulation_source, erp_dbw, channel_role, status, \
             valid_from, valid_to, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, $2, 448687500, 448687500, 12500, '11K0F3E', 'FM', false, 'SOURCE', \
             10.0, 'TX', 'ACTIVE', '2026-01-01', '2027-01-01', $3, $4\
         )",
    )
    .bind(station_id)
    .bind(channel_key)
    .bind(last_seen)
    .bind(ROW_HASH)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_and_channel_state_rows_use_snapshot_guc(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', '2026-09-30', true)")
        .execute(&mut *tx)
        .await
        .expect("snapshot GUC is set");
    let station_id = insert_station(&mut tx, "station-a", Some(date("2026-09-01"))).await;
    insert_channel(&mut tx, station_id, "chan-a", Some(date("2026-09-01"))).await;
    tx.commit().await.expect("transaction commits");

    let station_rows: Vec<(Uuid, NaiveDate, String, Option<String>, String)> = sqlx::query_as(
        "SELECT station_id, snapshot_date, business_key::text, station_name, status::text \
         FROM station_state_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("station state history is readable");
    assert_eq!(station_rows.len(), 1, "one station state row per insert");
    let (state_station_id, snapshot_date, business_key, station_name, status) = &station_rows[0];
    assert_eq!(*state_station_id, station_id);
    assert_eq!(*snapshot_date, date("2026-09-30"));
    assert_eq!(business_key, "station-a");
    assert_eq!(station_name.as_deref(), Some("Alpha"));
    assert_eq!(status, "ACTIVE");

    let (lat, lon): (f64, f64) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8 \
         FROM station_state_history",
    )
    .fetch_one(&pool)
    .await
    .expect("state location is readable");
    assert!((lat - 52.2297).abs() < 1e-6);
    assert!((lon - 21.0122).abs() < 1e-6);

    let channel_rows: Vec<(Uuid, NaiveDate, String, i64, String)> = sqlx::query_as(
        "SELECT station_id, snapshot_date, channel_key::text, freq_tx_hz, status::text \
         FROM station_channel_state_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("channel state history is readable");
    assert_eq!(channel_rows.len(), 1, "one channel state row per insert");
    let (state_station_id, snapshot_date, channel_key, freq_tx_hz, status) = &channel_rows[0];
    assert_eq!(*state_station_id, station_id);
    assert_eq!(*snapshot_date, date("2026-09-30"));
    assert_eq!(channel_key, "chan-a");
    assert_eq!(*freq_tx_hz, 448_687_500);
    assert_eq!(status, "ACTIVE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn updating_station_and_channel_status_records_second_state_rows(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', '2026-09-30', true)")
        .execute(&mut *tx)
        .await
        .expect("snapshot GUC is set");
    let station_id = insert_station(&mut tx, "station-a", Some(date("2026-09-01"))).await;
    insert_channel(&mut tx, station_id, "chan-a", Some(date("2026-09-01"))).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', '2026-09-30', true)")
        .execute(&mut *tx)
        .await
        .expect("snapshot GUC is set");
    sqlx::query("UPDATE stations SET status = 'EXPIRED' WHERE id = $1")
        .bind(station_id)
        .execute(&mut *tx)
        .await
        .expect("station status is updated");
    sqlx::query("UPDATE station_channels SET status = 'EXPIRED' WHERE station_id = $1")
        .bind(station_id)
        .execute(&mut *tx)
        .await
        .expect("channel status is updated");
    tx.commit().await.expect("transaction commits");

    let station_statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status::text FROM station_state_history WHERE station_id = $1 ORDER BY id",
    )
    .bind(station_id)
    .fetch_all(&pool)
    .await
    .expect("station state history is readable");
    assert_eq!(
        station_statuses,
        vec!["ACTIVE".to_string(), "EXPIRED".to_string()]
    );

    let channel_statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status::text FROM station_channel_state_history \
         WHERE station_id = $1 ORDER BY id",
    )
    .bind(station_id)
    .fetch_all(&pool)
    .await
    .expect("channel state history is readable");
    assert_eq!(
        channel_statuses,
        vec!["ACTIVE".to_string(), "EXPIRED".to_string()]
    );

    let dates: Vec<NaiveDate> = sqlx::query_scalar(
        "SELECT snapshot_date FROM station_state_history WHERE station_id = $1 ORDER BY id",
    )
    .bind(station_id)
    .fetch_all(&pool)
    .await
    .expect("state dates are readable");
    assert_eq!(dates, vec![date("2026-09-30"), date("2026-09-30")]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_insert_and_update_record_state_rows(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', '2026-10-01', true)")
        .execute(&mut *tx)
        .await
        .expect("snapshot GUC is set");
    let site_id = insert_network_site(&mut tx, "site-a", Some(date("2026-09-01"))).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', '2026-10-01', true)")
        .execute(&mut *tx)
        .await
        .expect("snapshot GUC is set");
    sqlx::query("UPDATE network_sites SET center_hz = 900000000, status = 'EXPIRED' WHERE id = $1")
        .bind(site_id)
        .execute(&mut *tx)
        .await
        .expect("network site is updated");
    tx.commit().await.expect("transaction commits");

    let rows: Vec<NetworkSiteStateRow> = sqlx::query_as(
        "SELECT site_id, snapshot_date, business_key::text, center_hz, status::text, \
                location_name \
         FROM network_site_state_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("network site state history is readable");
    assert_eq!(rows.len(), 2, "insert and update each record a state row");

    let (first_site_id, first_date, first_key, first_center, first_status, first_name) = &rows[0];
    assert_eq!(*first_site_id, site_id);
    assert_eq!(*first_date, date("2026-10-01"));
    assert_eq!(first_key, "site-a");
    assert_eq!(*first_center, Some(897_500_000));
    assert_eq!(first_status, "ACTIVE");
    assert_eq!(first_name.as_deref(), Some("Warszawa"));

    let (second_site_id, second_date, _, second_center, second_status, _) = &rows[1];
    assert_eq!(*second_site_id, site_id);
    assert_eq!(*second_date, date("2026-10-01"));
    assert_eq!(*second_center, Some(900_000_000));
    assert_eq!(second_status, "EXPIRED");

    let (lat, lon): (f64, f64) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8 \
         FROM network_site_state_history WHERE id = (SELECT max(id) FROM network_site_state_history)",
    )
    .fetch_one(&pool)
    .await
    .expect("site state location is readable");
    assert!((lat - 52.1).abs() < 1e-6);
    assert!((lon - 21.0).abs() < 1e-6);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn absent_guc_falls_back_to_last_seen_snapshot_or_current_date(pool: PgPool) {
    let mut tx = pool.begin().await.expect("transaction starts");
    let dated = insert_station(&mut tx, "station-dated", Some(date("2026-08-15"))).await;
    let undated = insert_station(&mut tx, "station-undated", None).await;
    insert_channel(&mut tx, dated, "chan-dated", Some(date("2026-08-15"))).await;
    insert_channel(&mut tx, undated, "chan-undated", None).await;
    tx.commit().await.expect("transaction commits");

    let dated_state: NaiveDate =
        sqlx::query_scalar("SELECT snapshot_date FROM station_state_history WHERE station_id = $1")
            .bind(dated)
            .fetch_one(&pool)
            .await
            .expect("dated station state is readable");
    assert_eq!(dated_state, date("2026-08-15"));

    let undated_state: NaiveDate =
        sqlx::query_scalar("SELECT snapshot_date FROM station_state_history WHERE station_id = $1")
            .bind(undated)
            .fetch_one(&pool)
            .await
            .expect("undated station state is readable");
    let today: NaiveDate = sqlx::query_scalar("SELECT CURRENT_DATE")
        .fetch_one(&pool)
        .await
        .expect("current date is readable");
    assert_eq!(undated_state, today);

    let channel_dates: Vec<(String, NaiveDate)> = sqlx::query_as(
        "SELECT channel_key::text, snapshot_date FROM station_channel_state_history \
         WHERE station_id IN ($1, $2) ORDER BY id",
    )
    .bind(dated)
    .bind(undated)
    .fetch_all(&pool)
    .await
    .expect("channel state history is readable");
    assert_eq!(
        channel_dates,
        vec![
            ("chan-dated".to_string(), date("2026-08-15")),
            ("chan-undated".to_string(), today),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn state_history_indexes_exist(pool: PgPool) {
    let expected = [
        "station_state_history_station_date_idx",
        "station_channel_state_history_station_date_idx",
        "network_site_state_history_site_date_idx",
    ];

    let existing: Vec<String> = sqlx::query_scalar(
        "SELECT indexname FROM pg_indexes \
         WHERE schemaname = 'public' AND indexname = ANY($1)",
    )
    .bind(expected)
    .fetch_all(&pool)
    .await
    .expect("index catalog is readable");

    for name in expected {
        assert!(
            existing.iter().any(|existing| existing == name),
            "missing index {name}"
        );
    }
}
