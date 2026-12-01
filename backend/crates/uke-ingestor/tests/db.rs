//! Database writer integration tests.
//!
//! These tests need a live PostGIS database. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p uke-ingestor --test db -- --ignored
//! ```

use chrono::{NaiveDate, Utc};
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, NetworkType,
    Polarization, RegistryType, SiteCategory, SourceType, StationKind,
};
use core_models::keys;
use core_models::models::{
    ChannelDraft, NetworkSiteDraft, RegistryEntryDraft, SourceDraft, StationDraft,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::db::DbWriter;
use uke_ingestor::drafts::{ParsedStation, PkpGsmRRow, PkpLineRow, ReferenceChannelRow, RunCounts};
use uke_ingestor::progress::{DEFAULT_BATCH_SIZE, SOURCE_BATCH_MAX};
use uke_ingestor::sources::Source;
use uuid::Uuid;

type NetworkSiteProvenance = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<chrono::DateTime<Utc>>,
);

type SourceHistoryRow = (NaiveDate, String, Option<String>, Option<String>, i32);

fn date(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("test date is valid")
}

fn snapshot(source: Source, dataset: &str, snapshot_date: &str, url: &str) -> Snapshot {
    Snapshot {
        source,
        dataset_id: dataset.to_string(),
        snapshot_date: date(snapshot_date),
        resource_url: url.to_string(),
        filename: format!("{dataset}.zip"),
        format: "zip".to_string(),
        title: dataset.to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn parsed_station(name: &str) -> ParsedStation {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.source_record_id = Some(format!("RRL/{name}"));
    station.permit_number = Some(format!("RRL/{name}/2020"));
    station.operator_name = Some("TEST OPERATOR".to_string());
    station.station_name = Some(name.to_string());
    station.location = Some(Coordinate::new(52.2297, 21.0122).expect("coordinate is valid"));
    station.location_name = Some("Warszawa".to_string());
    station.location_precision = LocationPrecision::Exact;
    station.coverage_radius_km = Some(5.0);
    station.valid_to = Some(date("2027-01-10"));
    station.data_quality = DataQuality::High;
    station.source_dataset = Some("1070".to_string());
    station.source_file = Some("rrl.xlsx".to_string());
    station.source_url = Some("https://example.test/rrl.xlsx".to_string());
    station.source_license = Some("CC BY 4.0".to_string());
    station.retrieved_at = Some(Utc::now());

    let mut channel = ChannelDraft::new(448_687_500);
    channel.bandwidth_hz = Some(12_500);
    channel.modulation = Modulation::Fm;
    channel.modulation_source = ModulationSource::Source;
    channel.polarization = Some(Polarization::Vertical);
    channel.channel_role = ChannelRole::Tx;
    channel.emission_code = Some("11K0F3E".to_string());
    station.channels = vec![channel];

    let mut source = SourceDraft::new(SourceType::Rrl, json!({"name": name}));
    source.source_record_id = Some(format!("RRL/{name}"));
    source.source_dataset = Some("1070".to_string());
    source.source_file = Some("rrl.xlsx".to_string());
    source.source_url = Some("https://example.test/rrl.xlsx".to_string());
    source.source_license = Some("CC BY 4.0".to_string());
    source.retrieved_at = Some(Utc::now());

    ParsedStation {
        station,
        sources: vec![source],
    }
}

async fn write_stations(
    pool: &PgPool,
    snapshot: &Snapshot,
    stations: Vec<ParsedStation>,
    expire: bool,
) -> (i64, RunCounts) {
    write_stations_with_batch(pool, snapshot, stations, expire, DEFAULT_BATCH_SIZE).await
}

async fn write_stations_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    stations: Vec<ParsedStation>,
    expire: bool,
    batch_size: usize,
) -> (i64, RunCounts) {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    writer
        .set_file_sha256(run_id, &"a".repeat(64))
        .await
        .expect("file hash is recorded");
    let counts = writer
        .write_stations(snapshot, run_id, stations, expire)
        .await
        .expect("stations are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    (run_id, counts)
}

type StationRowSnapshot = (
    String,
    Option<String>,
    String,
    bool,
    Option<String>,
    Option<f64>,
    Option<f64>,
    String,
    Option<NaiveDate>,
    Option<NaiveDate>,
);

type ChannelRowSnapshot = (String, String, i64, String, String);

type SourceRowSnapshot = (String, String, Option<String>, String, i32);

type StationHistorySnapshot = (String, String, Option<Value>, Value, Value);

type ExpiryOutcome = (
    RunCounts,
    RunCounts,
    Vec<(String, String)>,
    Vec<(String, String, String)>,
    Vec<StationHistorySnapshot>,
);

type NullIdentityRow = (
    Option<String>,
    Option<i32>,
    bool,
    Option<String>,
    Option<String>,
);

type StationBatchOutcome = (
    RunCounts,
    RunCounts,
    Vec<StationRowSnapshot>,
    Vec<ChannelRowSnapshot>,
    Vec<SourceRowSnapshot>,
    Vec<String>,
    i64,
);

async fn station_rows(pool: &PgPool) -> Vec<StationRowSnapshot> {
    sqlx::query_as(
        "SELECT s.business_key::text, s.station_name, s.status::text, \
                s.operator_id IS NOT NULL, s.source_record_id, \
                ST_Y(s.location::geometry)::float8, ST_X(s.location::geometry)::float8, \
                s.row_hash::text, s.first_seen_snapshot, s.last_seen_snapshot \
         FROM stations s ORDER BY s.business_key",
    )
    .fetch_all(pool)
    .await
    .expect("station rows are readable")
}

async fn channel_rows(pool: &PgPool) -> Vec<ChannelRowSnapshot> {
    sqlx::query_as(
        "SELECT s.business_key::text, c.channel_key::text, c.freq_tx_hz, \
                c.status::text, c.row_hash::text \
         FROM station_channels c JOIN stations s ON s.id = c.station_id \
         ORDER BY s.business_key, c.channel_key",
    )
    .fetch_all(pool)
    .await
    .expect("channel rows are readable")
}

async fn station_source_rows(pool: &PgPool) -> Vec<SourceRowSnapshot> {
    sqlx::query_as(
        "SELECT s.business_key::text, src.source_type, src.source_record_id, \
                src.row_hash::text, src.occurrence_count \
         FROM station_sources src JOIN stations s ON s.id = src.station_id \
         ORDER BY s.business_key, src.source_record_id NULLS FIRST, src.source_type",
    )
    .fetch_all(pool)
    .await
    .expect("source rows are readable")
}

fn normalize_history_timestamps(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.contains_key("last_confirmed_at") {
                map.insert("last_confirmed_at".to_string(), Value::Null);
            }
            for value in map.values_mut() {
                normalize_history_timestamps(value);
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_history_timestamps(item);
            }
        }
        _ => {}
    }
}

async fn history_rows(pool: &PgPool) -> Vec<StationHistorySnapshot> {
    let mut rows: Vec<StationHistorySnapshot> = sqlx::query_as(
        "SELECT s.business_key::text, h.action::text, h.before, h.after, h.diff \
         FROM station_history h JOIN stations s ON s.id = h.station_id \
         ORDER BY s.business_key, h.id",
    )
    .fetch_all(pool)
    .await
    .expect("history rows are readable");
    for (_, _, before, after, diff) in &mut rows {
        if let Some(before) = before {
            normalize_history_timestamps(before);
        }
        normalize_history_timestamps(after);
        normalize_history_timestamps(diff);
    }
    rows
}

async fn history_actions(pool: &PgPool) -> Vec<String> {
    let mut actions: Vec<String> =
        sqlx::query_scalar("SELECT action::text FROM station_history ORDER BY id")
            .fetch_all(pool)
            .await
            .expect("history actions are readable");
    actions.sort();
    actions
}

async fn clear_stations_and_operators(pool: &PgPool) {
    sqlx::query("DELETE FROM stations")
        .execute(pool)
        .await
        .expect("stations are cleared");
    sqlx::query("DELETE FROM operators")
        .execute(pool)
        .await
        .expect("operators are cleared");
}

fn station_with_channels(name: &str, frequencies: &[i64]) -> ParsedStation {
    let mut parsed = parsed_station(name);
    parsed.station.channels = frequencies
        .iter()
        .map(|frequency| {
            let mut channel = ChannelDraft::new(*frequency);
            channel.bandwidth_hz = Some(12_500);
            channel.modulation = Modulation::Fm;
            channel.modulation_source = ModulationSource::Source;
            channel.channel_role = ChannelRole::Tx;
            channel
        })
        .collect();
    parsed
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .expect("count query succeeds")
}

fn network_site(site_ref: &str, operator: &str) -> NetworkSiteDraft {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Gsm);
    site.source_record_id = Some(format!("GSM/{site_ref}"));
    site.permit_number = Some(format!("GSM/{site_ref}/2020"));
    site.operator_name = Some(operator.to_string());
    site.band_min_hz = Some(880_000_000);
    site.band_max_hz = Some(915_000_000);
    site.center_hz = Some(897_500_000);
    site.site_ref = Some(site_ref.to_string());
    site.location = Some(Coordinate::new(52.1, 21.0).expect("coordinate is valid"));
    site.location_name = Some("Warszawa".to_string());
    site.valid_to = Some(date("2027-01-01"));
    site.source_dataset = Some("1075".to_string());
    site.source_file = Some("gsm.xlsx".to_string());
    site.source_url = Some("https://example.test/1075.zip".to_string());
    site.source_license = Some("CC BY 4.0".to_string());
    site.retrieved_at = Some(Utc::now());
    site
}

async fn write_network_sites_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    sites: Vec<NetworkSiteDraft>,
    expire: bool,
    batch_size: usize,
) -> RunCounts {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    let counts = writer
        .write_network_sites(snapshot, run_id, sites, expire)
        .await
        .expect("network sites are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    counts
}

type NetworkSiteRowSnapshot = (
    Option<String>,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<f64>,
    Option<f64>,
);

type RegistryRowSnapshot = (
    String,
    Option<String>,
    String,
    Option<NaiveDate>,
    Option<i64>,
);

type ReferenceChannelRowSnapshot = (
    String,
    i64,
    Option<i32>,
    String,
    Vec<String>,
    Option<String>,
);

async fn network_site_rows(pool: &PgPool) -> Vec<NetworkSiteRowSnapshot> {
    sqlx::query_as(
        "SELECT s.site_ref, s.status::text, s.center_hz, s.band_min_hz, o.name, \
                ST_Y(s.location::geometry)::float8, ST_X(s.location::geometry)::float8 \
         FROM network_sites s LEFT JOIN operators o ON o.id = s.operator_id \
         ORDER BY s.site_ref",
    )
    .fetch_all(pool)
    .await
    .expect("network sites are readable")
}

async fn site_category(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT site_category FROM network_sites")
        .fetch_one(pool)
        .await
        .expect("site category is readable")
}

async fn clear_network_sites_and_operators(pool: &PgPool) {
    sqlx::query("DELETE FROM network_sites")
        .execute(pool)
        .await
        .expect("network sites are cleared");
    sqlx::query("DELETE FROM operators")
        .execute(pool)
        .await
        .expect("operators are cleared");
}

fn registry_entry(name: &str) -> RegistryEntryDraft {
    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    entry.permit_number = Some(format!("MAR/{name}/2020"));
    entry.name = Some(name.to_string());
    entry.callsign = Some(format!("SP{name}"));
    entry.mmsi = Some("123456789".to_string());
    entry.frequency_min_hz = Some(156_800_000);
    entry.frequency_max_hz = Some(156_825_000);
    entry.location_name = Some("Gdynia".to_string());
    entry.valid_to = Some(date("2027-01-01"));
    entry.source_dataset = Some("REGISTRY".to_string());
    entry.source_file = Some("registry.pdf".to_string());
    entry.source_url = Some("https://example.test/registry.pdf".to_string());
    entry.source_license = Some("CC BY 4.0".to_string());
    entry.retrieved_at = Some(Utc::now());
    entry
}

async fn write_registry_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    entries: Vec<RegistryEntryDraft>,
    batch_size: usize,
) -> RunCounts {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    let counts = writer
        .write_registry(snapshot, run_id, entries)
        .await
        .expect("registry entries are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    counts
}

async fn clear_registry_entries(pool: &PgPool) {
    sqlx::query("DELETE FROM registry_entries")
        .execute(pool)
        .await
        .expect("registry entries are cleared");
}

fn pkp_line(line_number: &str, name: &str) -> PkpLineRow {
    PkpLineRow {
        line_number: line_number.to_string(),
        name: name.to_string(),
        start_point: Some("WARSZAWA ZACHODNIA".to_string()),
        start_km: Some(2.405),
        end_point: Some("KATOWICE".to_string()),
        end_km: Some(318.686),
        notes: Some("line note".to_string()),
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp.xlsx".to_string()),
        valid_from: None,
        valid_to: None,
    }
}

fn gsm_r_segment(
    line_number: &str,
    region: Option<&str>,
    start_km: Option<f64>,
    end_km: Option<f64>,
    baseline: &str,
) -> PkpGsmRRow {
    PkpGsmRRow {
        line_number: line_number.to_string(),
        region: region.map(str::to_string),
        gsm_r_baseline: Some(baseline.to_string()),
        start_km,
        end_km,
        notes: Some("segment note".to_string()),
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp.xlsx".to_string()),
    }
}

async fn write_pkp_lines_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    lines: Vec<PkpLineRow>,
    batch_size: usize,
) -> RunCounts {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    let counts = writer
        .write_pkp_lines(snapshot, run_id, lines)
        .await
        .expect("PKP lines are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    counts
}

async fn write_pkp_gsm_r_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    segments: Vec<PkpGsmRRow>,
    batch_size: usize,
) -> RunCounts {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    let counts = writer
        .write_pkp_gsm_r(snapshot, run_id, segments)
        .await
        .expect("GSM-R segments are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    counts
}

async fn clear_pkp(pool: &PgPool) {
    sqlx::query("DELETE FROM pkp_gsm_r_segments")
        .execute(pool)
        .await
        .expect("GSM-R segments are cleared");
    sqlx::query("DELETE FROM pkp_lines")
        .execute(pool)
        .await
        .expect("PKP lines are cleared");
}

fn reference_channel(name: &str) -> ReferenceChannelRow {
    ReferenceChannelRow {
        channel_group: "PKP".to_string(),
        channel_name: name.to_string(),
        freq_hz: 150_500_000,
        bandwidth_hz: Some(12_500),
        mode: Some("FM".to_string()),
        description: Some(format!("PKP {name} channel")),
        geometry: None,
        line_ids: vec!["1".to_string(), "2".to_string()],
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp_channels.csv".to_string()),
        license: Some("CC BY 4.0".to_string()),
        confidence: "MEDIUM".to_string(),
        valid_from: None,
        valid_to: None,
    }
}

async fn write_reference_channels_with_batch(
    pool: &PgPool,
    snapshot: &Snapshot,
    channels: Vec<ReferenceChannelRow>,
    batch_size: usize,
) -> RunCounts {
    let writer = DbWriter::new(pool.clone()).with_batch_size(batch_size);
    let run_id = writer.start_run(snapshot).await.expect("run starts");
    let counts = writer
        .write_reference_channels(snapshot, run_id, channels)
        .await
        .expect("reference channels are written");
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");
    counts
}

async fn clear_reference_channels(pool: &PgPool) {
    sqlx::query("DELETE FROM reference_channels")
        .execute(pool)
        .await
        .expect("reference channels are cleared");
}

async fn begin_snapshot<'a>(
    pool: &'a PgPool,
    snapshot_date: &'a str,
) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut transaction = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', $1, true)")
        .bind(snapshot_date)
        .execute(&mut *transaction)
        .await
        .expect("snapshot GUC is set");
    transaction
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn inserts_new_station_and_created_history(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let (run_id, counts) = write_stations(&pool, &snap, vec![parsed_station("Alpha")], false).await;

    assert_eq!(counts.rows_read, 1);
    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 0);
    assert_eq!(counts.expired, 0);

    assert_eq!(count(&pool, "stations").await, 1);
    assert_eq!(count(&pool, "station_channels").await, 1);
    assert_eq!(count(&pool, "station_sources").await, 1);

    let (name, status, lat, lon): (Option<String>, String, Option<f64>, Option<f64>) =
        sqlx::query_as(
            "SELECT station_name, status::text, \
                ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8 \
         FROM stations",
        )
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    assert_eq!(name.as_deref(), Some("Alpha"));
    assert_eq!(status, "ACTIVE");
    assert!((lat.expect("latitude") - 52.2297).abs() < 1e-6);
    assert!((lon.expect("longitude") - 21.0122).abs() < 1e-6);

    let (action, before, after): (String, Option<Value>, Value) =
        sqlx::query_as("SELECT action::text, before, after FROM station_history")
            .fetch_one(&pool)
            .await
            .expect("history row is readable");
    assert_eq!(action, "CREATED");
    assert!(before.is_none());
    assert_eq!(after["station_name"], json!("Alpha"));
    assert_eq!(after["source_dataset"], json!("1070"));
    assert_eq!(after["source_file"], json!("rrl.xlsx"));
    assert_eq!(after["source_url"], json!("https://example.test/rrl.xlsx"));
    assert_eq!(after["source_license"], json!("CC BY 4.0"));
    assert!(
        after["retrieved_at"].is_string(),
        "the history payload keeps the retrieval timestamp"
    );
    assert_eq!(after["channels"][0]["freq_tx_hz"], json!(448_687_500));

    let (status, inserted): (String, i64) =
        sqlx::query_as("SELECT status, rows_inserted FROM ingest_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("run row is readable");
    assert_eq!(status, "SUCCEEDED");
    assert_eq!(inserted, 1);

    let sha: String = sqlx::query_scalar("SELECT file_sha256::text FROM ingest_runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .expect("run row is readable");
    assert_eq!(sha, "a".repeat(64));

    let writer = DbWriter::new(pool.clone());
    assert_eq!(
        writer
            .find_successful_run(&snap)
            .await
            .expect("successful run lookup"),
        Some(run_id)
    );

    let failed_run = writer.start_run(&snap).await.expect("run starts");
    writer
        .fail_run(failed_run, "boom")
        .await
        .expect("run fails");
    let (failed_status, error): (String, Option<String>) =
        sqlx::query_as("SELECT status, error FROM ingest_runs WHERE id = $1")
            .bind(failed_run)
            .fetch_one(&pool)
            .await
            .expect("failed run is readable");
    assert_eq!(failed_status, "FAILED");
    assert_eq!(error.as_deref(), Some("boom"));
    assert_eq!(
        writer
            .find_successful_run(&snap)
            .await
            .expect("successful run lookup"),
        Some(run_id)
    );

    let channel_freq: i64 = sqlx::query_scalar("SELECT freq_tx_hz FROM station_channels")
        .fetch_one(&pool)
        .await
        .expect("channel row is readable");
    assert_eq!(channel_freq, 448_687_500);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rerun_is_idempotent(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let (_, first) = write_stations(&pool, &snap, vec![parsed_station("Alpha")], false).await;
    let (_, second) = write_stations(&pool, &snap, vec![parsed_station("Alpha")], false).await;

    assert_eq!(first.inserted, 1);
    assert_eq!(second.rows_read, 1);
    assert_eq!(second.inserted, 0);
    assert_eq!(second.updated, 0);
    assert_eq!(second.expired, 0);

    assert_eq!(count(&pool, "stations").await, 1);
    assert_eq!(count(&pool, "station_channels").await, 1);
    assert_eq!(count(&pool, "station_sources").await, 1);
    assert_eq!(count(&pool, "station_history").await, 1);

    let station_occurrences: i32 = sqlx::query_scalar("SELECT occurrence_count FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    let source_occurrences: i32 =
        sqlx::query_scalar("SELECT occurrence_count FROM station_sources")
            .fetch_one(&pool)
            .await
            .expect("source row is readable");
    assert_eq!(station_occurrences, 1);
    assert_eq!(source_occurrences, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_state_history_records_old_and_new_provenance_without_raw(pool: PgPool) {
    const ROW_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    let mut tx = begin_snapshot(&pool, "2026-09-30").await;
    let station_id: Uuid = sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, station_name, station_kind, location, \
             location_precision, status, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, 'RRL', 'Source History', 'FB', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'EXACT', 'ACTIVE', '2026-09-30', $2\
         ) RETURNING id",
    )
    .bind("source-history")
    .bind(ROW_HASH)
    .fetch_one(&mut *tx)
    .await
    .expect("station is inserted");
    sqlx::query(
        "INSERT INTO station_sources (\
             station_id, source_type, source_record_id, source_dataset, source_file, \
             source_url, source_license, retrieved_at, raw, row_hash, occurrence_count\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', '1070', 'rrl.xlsx', 'https://example.test/old.xlsx', \
             'CC BY 4.0', '2026-09-30T00:00:00Z', '{\"payload\": \"old\"}'::jsonb, $2, 2\
         )",
    )
    .bind(station_id)
    .bind(ROW_HASH)
    .execute(&mut *tx)
    .await
    .expect("source is inserted");
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&pool, "2026-10-05").await;
    sqlx::query(
        "UPDATE station_sources \
         SET source_url = 'https://example.test/new.xlsx', \
             source_license = 'CC BY-SA 4.0' \
         WHERE station_id = $1",
    )
    .bind(station_id)
    .execute(&mut *tx)
    .await
    .expect("source is updated");
    tx.commit().await.expect("transaction commits");

    let rows: Vec<SourceHistoryRow> = sqlx::query_as(
        "SELECT snapshot_date, source_type, source_url, source_license, occurrence_count \
         FROM station_source_state_history ORDER BY snapshot_date, id",
    )
    .fetch_all(&pool)
    .await
    .expect("source history is readable");

    assert_eq!(rows.len(), 2, "one history row per snapshot: {rows:?}");
    assert_eq!(rows[0].0, date("2026-09-30"));
    assert_eq!(rows[0].1, "RRL");
    assert_eq!(rows[0].2.as_deref(), Some("https://example.test/old.xlsx"));
    assert_eq!(rows[0].3.as_deref(), Some("CC BY 4.0"));
    assert_eq!(rows[0].4, 2);
    assert_eq!(rows[1].0, date("2026-10-05"));
    assert_eq!(rows[1].1, "RRL");
    assert_eq!(rows[1].2.as_deref(), Some("https://example.test/new.xlsx"));
    assert_eq!(rows[1].3.as_deref(), Some("CC BY-SA 4.0"));
    assert_eq!(rows[1].4, 2);

    let has_raw: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM information_schema.columns \
             WHERE table_name = 'station_source_state_history' AND column_name = 'raw'\
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("column lookup succeeds");
    assert!(
        !has_raw,
        "source state history must never store raw payloads"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn changed_station_writes_modified_history(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Alpha")], false).await;

    // The business key normalizes station names, so an upper-case spelling keeps
    // the same identity. The data quality forces a new row hash; the frequency
    // change gives the station a new channel key.
    let mut changed = parsed_station("ALPHA");
    changed.station.data_quality = DataQuality::Medium;
    changed.station.channels[0].freq_tx_hz = 449_000_000;
    changed.station.channels[0].emission_code = Some("11K0F3E".to_string());

    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![changed], false).await;
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.inserted, 0);

    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action::text FROM station_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("history rows are readable");
    assert_eq!(actions, vec!["CREATED", "MODIFIED"]);

    let diff: Value =
        sqlx::query_scalar("SELECT diff FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("modified history is readable");
    assert_eq!(diff["station_name"], json!("ALPHA"));
    assert_eq!(diff["data_quality"], json!("MEDIUM"));

    let name: Option<String> = sqlx::query_scalar("SELECT station_name FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    assert_eq!(name.as_deref(), Some("ALPHA"));

    let channel_freq: i64 = sqlx::query_scalar(
        "SELECT freq_tx_hz FROM station_channels \
         WHERE freq_tx_hz = 449000000 AND status = 'ACTIVE'",
    )
    .fetch_one(&pool)
    .await
    .expect("active channel row is readable");
    assert_eq!(channel_freq, 449_000_000);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_update_expiry_marks_omitted_channel_as_changed(pool: PgPool) {
    // The writer has no physical channel delete. An omitted channel remains in
    // persisted state, so with `expire = false` it must still be present in the
    // `after` payload rather than silently disappearing from the diff. Only a
    // complete snapshot (`expire = true`) retires it, as a status change.
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let mut with_retired = parsed_station("ChannelDrop");
    let mut retired = with_retired.station.channels[0].clone();
    retired.freq_tx_hz = 449_000_000;
    with_retired.station.channels.push(retired);
    write_stations(&pool, &first, vec![with_retired], false).await;

    let retired_key: String =
        sqlx::query_scalar("SELECT channel_key::text FROM station_channels WHERE freq_tx_hz = $1")
            .bind(449_000_000_i64)
            .fetch_one(&pool)
            .await
            .expect("retired channel key is readable");

    let mut without_retired = parsed_station("ChannelDrop");
    without_retired.station.data_quality = DataQuality::Medium;
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![without_retired], false).await;
    assert_eq!(counts.updated, 1);

    assert_eq!(count(&pool, "station_channels").await, 2);
    let status: String =
        sqlx::query_scalar("SELECT status::text FROM station_channels WHERE channel_key = $1")
            .bind(&retired_key)
            .fetch_one(&pool)
            .await
            .expect("retired channel status is readable");
    assert_eq!(status, "ACTIVE");

    let (after, diff): (Value, Value) = sqlx::query_as(
        "SELECT after, diff FROM station_history \
         WHERE action = 'MODIFIED' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("modified history is readable");
    assert!(
        after["channels"]
            .as_array()
            .expect("after channels")
            .iter()
            .any(|channel| {
                channel["channel_key"].as_str() == Some(retired_key.as_str())
                    && channel["status"] == json!("ACTIVE")
            }),
        "expire = false must keep the omitted channel in the persisted after state"
    );
    assert_eq!(diff["channels"]["removed"], json!([]));

    let mut expired = parsed_station("ChannelDrop");
    expired.station.data_quality = DataQuality::High;
    let third = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-03",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &third, vec![expired], true).await;
    assert_eq!(counts.updated, 1);

    let (after, diff): (Value, Value) = sqlx::query_as(
        "SELECT after, diff FROM station_history \
         WHERE action = 'MODIFIED' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("expired modified history is readable");
    let changed = diff["channels"]["changed"]
        .as_array()
        .expect("channel change set");
    assert!(
        changed
            .iter()
            .any(|key| key.as_str() == Some(retired_key.as_str())),
        "the expiry path must report the omitted channel under changed: {changed:?}"
    );
    assert_eq!(
        diff["channels"]["removed"],
        json!([]),
        "expiry-marking must not be reported as a physical removal"
    );
    let retired_after = after["channels"]
        .as_array()
        .expect("after channels")
        .iter()
        .find(|channel| channel["channel_key"].as_str() == Some(retired_key.as_str()))
        .expect("omitted channel stays in the after payload");
    assert_eq!(retired_after["status"], json!("EXPIRED"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn modified_history_keeps_the_persisted_first_seen(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let mut created = parsed_station("FirstSeen");
    created.station.first_seen_snapshot = Some(date("2026-01-01"));
    created.station.last_seen_snapshot = Some(date("2026-01-01"));
    write_stations(&pool, &first, vec![created], false).await;

    // A source parser stamps its own run date; the persisted row still holds
    // the original first-seen date. History must not move it to day two.
    let mut changed = parsed_station("FirstSeen");
    changed.station.data_quality = DataQuality::Medium;
    changed.station.first_seen_snapshot = Some(date("2026-01-02"));
    changed.station.last_seen_snapshot = Some(date("2026-01-02"));
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![changed], false).await;
    assert_eq!(counts.updated, 1);

    let after: Value =
        sqlx::query_scalar("SELECT after FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("modified history is readable");
    assert_eq!(after["first_seen_snapshot"], json!("2026-01-01"));
    assert_eq!(after["last_seen_snapshot"], json!("2026-01-02"));

    let (first_seen, last_seen): (NaiveDate, NaiveDate) =
        sqlx::query_as("SELECT first_seen_snapshot, last_seen_snapshot FROM stations")
            .fetch_one(&pool)
            .await
            .expect("persisted station dates are readable");
    assert_eq!(first_seen, date("2026-01-01"));
    assert_eq!(last_seen, date("2026-01-02"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn missing_station_expires_and_readds(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Alpha")], true).await;

    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, expired) = write_stations(&pool, &second, Vec::new(), true).await;
    assert_eq!(expired.expired, 1);

    let status: String = sqlx::query_scalar("SELECT status::text FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    assert_eq!(status, "EXPIRED");

    let channel_status: String = sqlx::query_scalar("SELECT status::text FROM station_channels")
        .fetch_one(&pool)
        .await
        .expect("channel row is readable");
    assert_eq!(channel_status, "EXPIRED");

    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action::text FROM station_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("history rows are readable");
    assert_eq!(actions, vec!["CREATED", "EXPIRED"]);

    let (after, diff): (Value, Value) =
        sqlx::query_as("SELECT after, diff FROM station_history WHERE action = 'EXPIRED'")
            .fetch_one(&pool)
            .await
            .expect("expired history is readable");
    assert_eq!(after["status"], json!("EXPIRED"));
    assert_eq!(after["channels"][0]["status"], json!("EXPIRED"));
    let changed = diff["channels"]["changed"]
        .as_array()
        .expect("channel change set");
    assert_eq!(changed.len(), 1);

    let third = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-03",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &third, vec![parsed_station("Alpha")], true).await;

    let status: String = sqlx::query_scalar("SELECT status::text FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    assert_eq!(status, "ACTIVE");
    let channel_status: String = sqlx::query_scalar("SELECT status::text FROM station_channels")
        .fetch_one(&pool)
        .await
        .expect("channel row is readable");
    assert_eq!(channel_status, "ACTIVE");

    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action::text FROM station_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("history rows are readable");
    assert_eq!(actions, vec!["CREATED", "EXPIRED", "REACTIVATED"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn reverse_radiolink_sources_do_not_duplicate(pool: PgPool) {
    let mut parsed = parsed_station("Link");
    parsed.station.source_type = SourceType::Radiolink;
    parsed.station.station_kind = StationKind::Link;
    parsed.station.link_group_key = Some("link-group".to_string());

    let mut first = parsed.sources[0].clone();
    first.source_type = SourceType::Radiolink;
    first.source_record_id = Some("A".to_string());
    first.raw = json!({"direction": "AB"});

    let mut second = first.clone();
    second.source_record_id = Some("B".to_string());
    second.raw = json!({"direction": "BA"});

    parsed.sources = vec![first, second];

    let snap = snapshot(
        Source::Radiolink,
        "1066",
        "2026-01-01",
        "https://example.test/1066.zip",
    );
    write_stations(&pool, &snap, vec![parsed], false).await;

    assert_eq!(count(&pool, "stations").await, 1);
    assert_eq!(count(&pool, "station_channels").await, 1);
    assert_eq!(count(&pool, "station_sources").await, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_duplicate_identity_within_batch_keeps_last(pool: PgPool) {
    let mut parsed = parsed_station("Source Duplicate");
    let mut first = parsed.sources[0].clone();
    first.source_dataset = Some("FIRST".to_string());
    let mut last = first.clone();
    last.source_dataset = Some("LAST".to_string());
    parsed.sources = vec![first, last];

    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &snap, vec![parsed], false).await;

    assert_eq!(
        count(&pool, "station_sources").await,
        1,
        "one source identity must be inserted once"
    );
    let dataset: String = sqlx::query_scalar("SELECT source_dataset FROM station_sources")
        .fetch_one(&pool)
        .await
        .expect("source row is readable");
    assert_eq!(dataset, "LAST", "the last duplicate must win");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_batch_is_capped_without_dropping_rows(pool: PgPool) {
    let mut parsed = parsed_station("Source Many");
    let template = parsed.sources[0].clone();
    parsed.sources = (0..=SOURCE_BATCH_MAX)
        .map(|index| {
            let mut source = template.clone();
            source.source_record_id = Some(format!("RRL/many/{index}"));
            source.raw = json!({"index": index});
            source
        })
        .collect();

    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &snap, vec![parsed], false).await;

    assert_eq!(
        count(&pool, "station_sources").await,
        (SOURCE_BATCH_MAX + 1) as i64,
        "chunking must not drop source rows"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn registry_upsert_is_idempotent(pool: PgPool) {
    let snap = snapshot(
        Source::Registry,
        "REGISTRY",
        "2026-01-01",
        "https://example.test/registry.pdf",
    );

    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    entry.permit_number = Some("MAR/1/2020".to_string());
    entry.name = Some("SHIP ONE".to_string());
    entry.callsign = Some("SP123".to_string());
    entry.mmsi = Some("123456789".to_string());
    entry.frequency_min_hz = Some(156_800_000);
    entry.frequency_max_hz = Some(156_825_000);
    entry.location_name = Some("Gdynia".to_string());
    entry.valid_to = Some(date("2027-01-01"));
    entry.source_dataset = Some("REGISTRY".to_string());
    entry.source_file = Some("registry.pdf".to_string());
    entry.source_url = Some("https://example.test/registry.pdf".to_string());
    entry.source_license = Some("CC BY 4.0".to_string());
    entry.retrieved_at = Some(Utc::now());

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");
    let first = writer
        .write_registry(&snap, run, vec![entry.clone()])
        .await
        .expect("registry is written");
    writer.finish_run(run, first).await.expect("run finishes");

    let run = writer.start_run(&snap).await.expect("run starts");
    let second = writer
        .write_registry(&snap, run, vec![entry])
        .await
        .expect("registry is written");
    writer.finish_run(run, second).await.expect("run finishes");

    assert_eq!(first.inserted, 1);
    assert_eq!(second.inserted, 0);
    assert_eq!(count(&pool, "registry_entries").await, 1);

    let (name, status): (Option<String>, String) =
        sqlx::query_as("SELECT name, status::text FROM registry_entries")
            .fetch_one(&pool)
            .await
            .expect("registry row is readable");
    assert_eq!(name.as_deref(), Some("SHIP ONE"));
    assert_eq!(status, "ACTIVE");

    let mut old_entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    old_entry.name = Some("OLD SHIP".to_string());
    old_entry.valid_to = Some(date("2020-01-01"));
    let run = writer.start_run(&snap).await.expect("run starts");
    writer
        .write_registry(&snap, run, vec![old_entry])
        .await
        .expect("expired registry entry is written");
    writer
        .finish_run(run, RunCounts::default())
        .await
        .expect("run finishes");

    let status: String =
        sqlx::query_scalar("SELECT status::text FROM registry_entries WHERE name = 'OLD SHIP'")
            .fetch_one(&pool)
            .await
            .expect("expired registry row is readable");
    assert_eq!(status, "EXPIRED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn registry_batch_sizes_match(pool: PgPool) {
    let snap = snapshot(
        Source::Registry,
        "REGISTRY",
        "2026-01-01",
        "https://example.test/registry.pdf",
    );
    let entries = vec![
        registry_entry("SHIP ONE"),
        registry_entry("SHIP TWO"),
        registry_entry("SHIP THREE"),
    ];

    let mut outcomes = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_registry_entries(&pool).await;
        let counts = write_registry_with_batch(&pool, &snap, entries.clone(), batch_size).await;
        let rows: Vec<RegistryRowSnapshot> = sqlx::query_as(
            "SELECT business_key::text, name, status::text, valid_to, frequency_min_hz \
                 FROM registry_entries ORDER BY business_key",
        )
        .fetch_all(&pool)
        .await
        .expect("registry entries are readable");
        outcomes.push((
            counts.rows_read,
            counts.inserted,
            counts.updated,
            counts.expired,
            rows,
        ));
    }

    assert_eq!(outcomes[0], outcomes[1], "batch size 1 and 2 must agree");
    assert_eq!(outcomes[0], outcomes[2], "batch sizes must not change rows");
    assert_eq!(outcomes[0].1, 3, "all three entries are new");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn registry_duplicate_within_batch_updates_once(pool: PgPool) {
    let snap = snapshot(
        Source::Registry,
        "REGISTRY",
        "2026-01-01",
        "https://example.test/registry.pdf",
    );
    let first = registry_entry("SHIP ONE");
    let mut last = first.clone();
    last.valid_to = Some(date("2028-01-01"));

    let counts = write_registry_with_batch(&pool, &snap, vec![first, last], 500).await;

    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 0, "the duplicate collapses before matching");
    assert_eq!(count(&pool, "registry_entries").await, 1);
    let valid_to: Option<NaiveDate> = sqlx::query_scalar("SELECT valid_to FROM registry_entries")
        .fetch_one(&pool)
        .await
        .expect("registry entry is readable");
    assert_eq!(valid_to, Some(date("2028-01-01")), "the last row wins");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn registry_confirmed_dead_is_preserved(pool: PgPool) {
    let first_snapshot = snapshot(
        Source::Registry,
        "REGISTRY",
        "2026-01-01",
        "https://example.test/registry.pdf",
    );
    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    entry.permit_number = Some("MAR/DEAD/2020".to_string());
    entry.name = Some("CONFIRMED DEAD SHIP".to_string());
    entry.callsign = Some("SPDEAD".to_string());
    entry.valid_to = Some(date("2027-01-01"));

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&first_snapshot).await.expect("run starts");
    let counts = writer
        .write_registry(&first_snapshot, run, vec![entry.clone()])
        .await
        .expect("registry entry is written");
    writer.finish_run(run, counts).await.expect("run finishes");
    sqlx::query("UPDATE registry_entries SET status = 'CONFIRMED_DEAD'")
        .execute(&pool)
        .await
        .expect("entry is marked confirmed dead");

    let second_snapshot = snapshot(
        Source::Registry,
        "REGISTRY",
        "2026-02-01",
        "https://example.test/registry.pdf",
    );
    entry.valid_to = Some(date("2028-01-01"));
    let run = writer
        .start_run(&second_snapshot)
        .await
        .expect("run starts");
    let counts = writer
        .write_registry(&second_snapshot, run, vec![entry])
        .await
        .expect("changed registry entry is written");
    writer.finish_run(run, counts).await.expect("run finishes");

    let (status, valid_to): (String, NaiveDate) =
        sqlx::query_as("SELECT status::text, valid_to FROM registry_entries")
            .fetch_one(&pool)
            .await
            .expect("registry entry is readable");
    assert_eq!(status, "CONFIRMED_DEAD");
    assert_eq!(valid_to, date("2028-01-01"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_lines_and_segments_upsert(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_LINES",
        "2026-01-01",
        "https://example.test/pkp.xlsx",
    );
    let line = PkpLineRow {
        line_number: "1".to_string(),
        name: "WARSZAWA ZACHODNIA - KATOWICE".to_string(),
        start_point: Some("WARSZAWA ZACHODNIA".to_string()),
        start_km: Some(2.405),
        end_point: Some("KATOWICE".to_string()),
        end_km: Some(318.686),
        notes: Some("line note".to_string()),
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp.xlsx".to_string()),
        valid_from: None,
        valid_to: None,
    };
    let segment = PkpGsmRRow {
        line_number: "1".to_string(),
        region: Some("IZ WARSZAWA".to_string()),
        gsm_r_baseline: Some("Baseline 1".to_string()),
        start_km: Some(16.79),
        end_km: Some(70.55),
        notes: Some("segment note".to_string()),
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp.xlsx".to_string()),
    };

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");
    let first_lines = writer
        .write_pkp_lines(&snap, run, vec![line.clone()])
        .await
        .expect("lines are written");
    let first_segments = writer
        .write_pkp_gsm_r(&snap, run, vec![segment.clone()])
        .await
        .expect("segments are written");
    writer
        .finish_run(run, first_lines)
        .await
        .expect("run finishes");

    let run = writer.start_run(&snap).await.expect("run starts");
    let second_lines = writer
        .write_pkp_lines(&snap, run, vec![line])
        .await
        .expect("lines are written");
    let second_segments = writer
        .write_pkp_gsm_r(&snap, run, vec![segment])
        .await
        .expect("segments are written");
    writer
        .finish_run(run, second_lines)
        .await
        .expect("run finishes");

    assert_eq!(first_lines.inserted, 1);
    assert_eq!(first_segments.inserted, 1);
    assert_eq!(second_lines.inserted, 0);
    assert_eq!(second_segments.inserted, 0);
    assert_eq!(count(&pool, "pkp_lines").await, 1);
    assert_eq!(count(&pool, "pkp_gsm_r_segments").await, 1);

    let (line_name, region): (String, Option<String>) = sqlx::query_as(
        "SELECT l.name, s.region \
         FROM pkp_lines l JOIN pkp_gsm_r_segments s USING (line_number)",
    )
    .fetch_one(&pool)
    .await
    .expect("segment joins its line");
    assert_eq!(line_name, "WARSZAWA ZACHODNIA - KATOWICE");
    assert_eq!(region.as_deref(), Some("IZ WARSZAWA"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_lines_batch_sizes_match(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_LINES",
        "2026-01-01",
        "https://example.test/pkp.xlsx",
    );
    let lines = vec![
        pkp_line("1", "WARSZAWA ZACHODNIA - KATOWICE"),
        pkp_line("2", "WARSZAWA - TERESPOL"),
        pkp_line("3", "POZNAN - WROCLAW"),
    ];

    let mut outcomes = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_pkp(&pool).await;
        let counts = write_pkp_lines_with_batch(&pool, &snap, lines.clone(), batch_size).await;
        let rows: Vec<(String, String, Option<f64>, Option<f64>)> = sqlx::query_as(
            "SELECT line_number, name, start_km::float8, end_km::float8 \
             FROM pkp_lines ORDER BY line_number",
        )
        .fetch_all(&pool)
        .await
        .expect("PKP lines are readable");
        outcomes.push((
            counts.rows_read,
            counts.inserted,
            counts.updated,
            counts.expired,
            rows,
        ));
    }

    assert_eq!(outcomes[0], outcomes[1], "batch size 1 and 2 must agree");
    assert_eq!(outcomes[0], outcomes[2], "batch sizes must not change rows");
    assert_eq!(outcomes[0].1, 3, "all three lines are new");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_gsm_r_batch_matches_null_identity_semantics(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_LINES",
        "2026-01-01",
        "https://example.test/pkp.xlsx",
    );
    write_pkp_lines_with_batch(&pool, &snap, vec![pkp_line("1", "LINE ONE")], 500).await;
    let first = write_pkp_gsm_r_with_batch(
        &pool,
        &snap,
        vec![gsm_r_segment("1", None, None, None, "Baseline A")],
        500,
    )
    .await;
    assert_eq!(first.inserted, 1);

    let second = write_pkp_gsm_r_with_batch(
        &pool,
        &snap,
        vec![gsm_r_segment("1", None, None, None, "Baseline B")],
        500,
    )
    .await;

    assert_eq!(second.inserted, 0, "NULL keys must not create a duplicate");
    assert_eq!(second.updated, 1);
    assert_eq!(count(&pool, "pkp_gsm_r_segments").await, 1);
    let baseline: Option<String> =
        sqlx::query_scalar("SELECT gsm_r_baseline FROM pkp_gsm_r_segments")
            .fetch_one(&pool)
            .await
            .expect("GSM-R segment is readable");
    assert_eq!(baseline.as_deref(), Some("Baseline B"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_gsm_r_duplicate_within_batch_updates_once(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_LINES",
        "2026-01-01",
        "https://example.test/pkp.xlsx",
    );
    write_pkp_lines_with_batch(&pool, &snap, vec![pkp_line("1", "LINE ONE")], 500).await;

    let first = gsm_r_segment(
        "1",
        Some("IZ WARSZAWA"),
        Some(16.79),
        Some(70.55),
        "Baseline A",
    );
    let mut last = first.clone();
    last.gsm_r_baseline = Some("Baseline B".to_string());
    let counts = write_pkp_gsm_r_with_batch(&pool, &snap, vec![first, last], 500).await;

    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 0, "the duplicate collapses before matching");
    assert_eq!(count(&pool, "pkp_gsm_r_segments").await, 1);
    let baseline: Option<String> =
        sqlx::query_scalar("SELECT gsm_r_baseline FROM pkp_gsm_r_segments")
            .fetch_one(&pool)
            .await
            .expect("GSM-R segment is readable");
    assert_eq!(baseline.as_deref(), Some("Baseline B"), "the last row wins");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn reference_channels_batch_sizes_match(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_REFERENCE",
        "2026-01-01",
        "https://example.test/pkp_channels.csv",
    );
    let channels = vec![
        reference_channel("R8"),
        reference_channel("R9"),
        reference_channel("R10"),
    ];

    let mut outcomes = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_reference_channels(&pool).await;
        let counts =
            write_reference_channels_with_batch(&pool, &snap, channels.clone(), batch_size).await;
        let rows: Vec<ReferenceChannelRowSnapshot> = sqlx::query_as(
            "SELECT channel_name, freq_hz, bandwidth_hz, confidence, line_ids, mode \
                 FROM reference_channels ORDER BY channel_name",
        )
        .fetch_all(&pool)
        .await
        .expect("reference channels are readable");
        outcomes.push((
            counts.rows_read,
            counts.inserted,
            counts.updated,
            counts.expired,
            rows,
        ));
    }

    assert_eq!(outcomes[0], outcomes[1], "batch size 1 and 2 must agree");
    assert_eq!(outcomes[0], outcomes[2], "batch sizes must not change rows");
    assert_eq!(outcomes[0].1, 3, "all three channels are new");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_gsm_r_dedupes_at_numeric_precision(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_LINES",
        "2026-01-01",
        "https://example.test/pkp.xlsx",
    );
    write_pkp_lines_with_batch(&pool, &snap, vec![pkp_line("1", "LINE ONE")], 500).await;

    // Rust's f64 product rounds 0.5005 * 1000 below the half, while Postgres
    // numeric(8,3) rounds the decimal up. Both 0.5005 and 0.5006 are 0.501 in
    // the table, so deduplication must happen at database precision.
    let first = gsm_r_segment(
        "1",
        Some("IZ WARSZAWA"),
        Some(0.5005),
        Some(0.6005),
        "Baseline A",
    );
    let mut last = first.clone();
    last.start_km = Some(0.5006);
    last.end_km = Some(0.6006);
    last.gsm_r_baseline = Some("Baseline B".to_string());

    let counts = write_pkp_gsm_r_with_batch(&pool, &snap, vec![first, last], 500).await;

    assert_eq!(counts.rows_read, 2);
    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 0);
    assert_eq!(count(&pool, "pkp_gsm_r_segments").await, 1);
    let (start_km, end_km, baseline): (Option<f64>, Option<f64>, Option<String>) = sqlx::query_as(
        "SELECT start_km::float8, end_km::float8, gsm_r_baseline FROM pkp_gsm_r_segments",
    )
    .fetch_one(&pool)
    .await
    .expect("GSM-R segment is readable");
    assert!((start_km.expect("start km") - 0.501).abs() < 1e-9);
    assert!((end_km.expect("end km") - 0.601).abs() < 1e-9);
    assert_eq!(baseline.as_deref(), Some("Baseline B"), "the last row wins");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn reference_channel_confidence_defaults_and_reviewed_at_refreshes(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_REFERENCE",
        "2026-01-01",
        "https://example.test/pkp_channels.csv",
    );
    let mut channel = reference_channel("R8");
    channel.confidence = "   ".to_string();

    write_reference_channels_with_batch(&pool, &snap, vec![channel.clone()], 500).await;
    let (confidence, reviewed_at): (String, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT confidence, reviewed_at FROM reference_channels")
            .fetch_one(&pool)
            .await
            .expect("reference channel is readable");
    assert_eq!(confidence, "MEDIUM");
    assert!(
        reviewed_at.is_some(),
        "the batch path must stamp reviewed_at"
    );

    sqlx::query(
        "UPDATE reference_channels \
         SET reviewed_at = '2000-01-01T00:00:00Z', description = 'old description'",
    )
    .execute(&pool)
    .await
    .expect("reviewed_at is aged");

    channel.description = Some("new description".to_string());
    write_reference_channels_with_batch(&pool, &snap, vec![channel], 500).await;

    let (description, reviewed_at): (Option<String>, chrono::DateTime<Utc>) =
        sqlx::query_as("SELECT description, reviewed_at FROM reference_channels")
            .fetch_one(&pool)
            .await
            .expect("updated reference channel is readable");
    assert_eq!(description.as_deref(), Some("new description"));
    assert!(
        reviewed_at
            > chrono::DateTime::parse_from_rfc3339("2000-01-02T00:00:00Z")
                .expect("reference timestamp")
                .with_timezone(&Utc),
        "the batch path must refresh reviewed_at"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_writer_reports_progress_before_finish(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let writer = DbWriter::new(pool.clone());
    let run_id = writer.start_run(&snap).await.expect("run starts");
    let writer = writer.with_progress(uke_ingestor::progress::ProgressReporter::new(
        pool.clone(),
        run_id,
        "GSM",
    ));

    let counts = writer
        .write_network_sites(
            &snap,
            run_id,
            vec![
                network_site("SITE-1", "OP A"),
                network_site("SITE-2", "OP B"),
            ],
            true,
        )
        .await
        .expect("network sites are written");
    assert_eq!(counts.inserted, 2);

    let (status, processed, inserted, updated, expired): (String, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT status, rows_processed, rows_inserted, rows_updated, rows_expired \
             FROM ingest_runs WHERE id = $1",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .expect("run progress is readable");
    assert_eq!(status, "RUNNING", "progress is visible before finish_run");
    assert_eq!(
        (processed, inserted, updated, expired),
        (2, 2, 0, 0),
        "the writer flushes its batch counters before committing"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_sites_upsert_and_expire(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );

    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Gsm);
    site.source_record_id = Some("GSM/1".to_string());
    site.permit_number = Some("GSM/1/2020".to_string());
    site.operator_name = Some("MOBILE OPERATOR".to_string());
    site.band_min_hz = Some(880_000_000);
    site.band_max_hz = Some(915_000_000);
    site.center_hz = Some(897_500_000);
    site.site_ref = Some("SITE-1".to_string());
    site.location = Some(Coordinate::new(52.1, 21.0).expect("coordinate is valid"));
    site.location_name = Some("Warszawa".to_string());
    site.valid_to = Some(date("2027-01-01"));
    site.source_dataset = Some("1075".to_string());
    site.source_file = Some("gsm.xlsx".to_string());
    site.source_url = Some("https://example.test/1075.zip".to_string());
    site.source_license = Some("CC BY 4.0".to_string());
    site.retrieved_at = Some(Utc::now());

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");
    let first = writer
        .write_network_sites(&snap, run, vec![site.clone()], true)
        .await
        .expect("sites are written");
    writer.finish_run(run, first).await.expect("run finishes");

    let run = writer.start_run(&snap).await.expect("run starts");
    let mut unchanged_site = site.clone();
    unchanged_site.source_dataset = Some("1075-rerun".to_string());
    unchanged_site.source_file = Some("gsm-rerun.xlsx".to_string());
    unchanged_site.source_url = Some("https://example.test/1075-rerun.zip".to_string());
    unchanged_site.source_license = Some("CC BY 4.0 updated".to_string());
    let refreshed_at = Utc::now() + chrono::Duration::seconds(10);
    unchanged_site.retrieved_at = Some(refreshed_at);
    let second = writer
        .write_network_sites(&snap, run, vec![unchanged_site], true)
        .await
        .expect("sites are written");
    writer.finish_run(run, second).await.expect("run finishes");

    assert_eq!(first.inserted, 1);
    assert_eq!(second.inserted, 0);
    assert_eq!(second.updated, 0, "preserve same-row count behavior");
    assert_eq!(count(&pool, "network_sites").await, 1);

    let (dataset, file, url, license, retrieved_at): NetworkSiteProvenance = sqlx::query_as(
        "SELECT source_dataset, source_file, source_url, source_license, retrieved_at \
         FROM network_sites",
    )
    .fetch_one(&pool)
    .await
    .expect("network site provenance is readable");
    assert_eq!(dataset.as_deref(), Some("1075-rerun"));
    assert_eq!(file.as_deref(), Some("gsm-rerun.xlsx"));
    assert_eq!(url.as_deref(), Some("https://example.test/1075-rerun.zip"));
    assert_eq!(license.as_deref(), Some("CC BY 4.0 updated"));
    assert_eq!(
        retrieved_at.map(|value| value.timestamp_micros()),
        Some(refreshed_at.timestamp_micros())
    );

    let (status, operator_id, lat): (String, Option<i32>, Option<f64>) = sqlx::query_as(
        "SELECT status::text, operator_id, ST_Y(location::geometry)::float8 \
         FROM network_sites",
    )
    .fetch_one(&pool)
    .await
    .expect("network site is readable");
    assert_eq!(status, "ACTIVE");
    assert!(operator_id.is_some());
    assert!((lat.expect("latitude") - 52.1).abs() < 1e-6);

    let run = writer.start_run(&snap).await.expect("run starts");
    let third = writer
        .write_network_sites(&snap, run, Vec::new(), true)
        .await
        .expect("sites are written");
    writer.finish_run(run, third).await.expect("run finishes");
    assert_eq!(third.expired, 1);

    let status: String = sqlx::query_scalar("SELECT status::text FROM network_sites")
        .fetch_one(&pool)
        .await
        .expect("network site is readable");
    assert_eq!(status, "EXPIRED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn site_category_migration_reaches_version_18(pool: PgPool) {
    let applied: Option<bool> =
        sqlx::query_scalar("SELECT success FROM _sqlx_migrations WHERE version = 18")
            .fetch_optional(&pool)
            .await
            .expect("migration 18 is readable");
    assert_eq!(
        applied,
        Some(true),
        "migration 18 must be recorded as successful"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_site_category_persists_on_insert_update_and_seen(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let writer = DbWriter::new(pool.clone());

    let mut site = network_site("SITE-1", "OP A");
    site.site_category = SiteCategory::Other;

    let run = writer.start_run(&snap).await.expect("run starts");
    let inserted = writer
        .write_network_sites(&snap, run, vec![site.clone()], true)
        .await
        .expect("sites are written");
    writer
        .finish_run(run, inserted)
        .await
        .expect("run finishes");
    assert_eq!(inserted.inserted, 1);
    assert_eq!(site_category(&pool).await, "OTHER");

    // Changing a hashed field goes through the update batch.
    let mut changed = site.clone();
    changed.center_hz = Some(900_000_000);
    changed.site_category = SiteCategory::Bts;
    let run = writer.start_run(&snap).await.expect("run starts");
    let updated = writer
        .write_network_sites(&snap, run, vec![changed.clone()], true)
        .await
        .expect("sites are written");
    writer.finish_run(run, updated).await.expect("run finishes");
    assert_eq!(updated.updated, 1);
    assert_eq!(site_category(&pool).await, "BTS");

    // The category is not part of the row hash, so a category-only change
    // lands in the seen batch and still has to sync the column.
    let mut seen_only = changed;
    seen_only.site_category = SiteCategory::Other;
    let run = writer.start_run(&snap).await.expect("run starts");
    let seen = writer
        .write_network_sites(&snap, run, vec![seen_only], true)
        .await
        .expect("sites are written");
    writer.finish_run(run, seen).await.expect("run finishes");
    assert_eq!(seen.updated, 0);
    assert_eq!(site_category(&pool).await, "OTHER");
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn migration_0018_backfills_existing_network_sites_and_ingest_runs(pool: PgPool) {
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&migrations_dir)
        .expect("migrations directory is readable")
        .map(|entry| entry.expect("migration directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "sql"))
        .collect();
    paths.sort();

    for path in &paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("migration file name is UTF-8");
        if name.starts_with("0018_") {
            break;
        }
        let sql = std::fs::read_to_string(path).expect("migration is readable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("{name} applies: {error}"));
    }

    sqlx::query(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash) \
         VALUES (repeat('a', 64), 'GSM', 'GSM', repeat('a', 64))",
    )
    .execute(&pool)
    .await
    .expect("legacy network site is inserted");
    sqlx::query("INSERT INTO ingest_runs (source_type, status) VALUES ('GSM', 'RUNNING')")
        .execute(&pool)
        .await
        .expect("legacy ingest run is inserted");

    let migration =
        std::fs::read_to_string(migrations_dir.join("0018_ingest_quality_and_site_category.sql"))
            .expect("migration 0018 is readable");
    sqlx::raw_sql(sqlx::AssertSqlSafe(migration))
        .execute(&pool)
        .await
        .expect("migration 0018 applies on a version-17 database");

    let category: String = sqlx::query_scalar("SELECT site_category FROM network_sites")
        .fetch_one(&pool)
        .await
        .expect("legacy network site is readable");
    assert_eq!(category, "BTS");

    let counters: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT rows_skipped, rows_deduplicated FROM ingest_runs")
            .fetch_one(&pool)
            .await
            .expect("legacy ingest run is readable");
    assert_eq!(counters, (None, None));

    let category: String = sqlx::query_scalar(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash) \
         VALUES (repeat('b', 64), 'GSM', 'GSM', repeat('b', 64)) RETURNING site_category",
    )
    .fetch_one(&pool)
    .await
    .expect("new network site is inserted");
    assert_eq!(category, "BTS");

    let counters: (Option<i64>, Option<i64>) = sqlx::query_as(
        "INSERT INTO ingest_runs (source_type) VALUES ('GSM') \
         RETURNING rows_skipped, rows_deduplicated",
    )
    .fetch_one(&pool)
    .await
    .expect("new ingest run is inserted");
    assert_eq!(counters, (None, None));

    assert!(
        sqlx::query("UPDATE network_sites SET site_category = 'UNKNOWN'")
            .execute(&pool)
            .await
            .is_err(),
        "site_category check constraint must reject unknown categories"
    );
    assert!(
        sqlx::query("UPDATE ingest_runs SET rows_skipped = -1")
            .execute(&pool)
            .await
            .is_err(),
        "rows_skipped check constraint must reject negative counters"
    );
    assert!(
        sqlx::query("UPDATE ingest_runs SET rows_deduplicated = -1")
            .execute(&pool)
            .await
            .is_err(),
        "rows_deduplicated check constraint must reject negative counters"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_sites_batch_sizes_match(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let sites = vec![
        network_site("SITE-1", "OP A"),
        network_site("SITE-2", "OP B"),
        network_site("SITE-3", "OP A"),
    ];

    let mut outcomes = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_network_sites_and_operators(&pool).await;
        let counts =
            write_network_sites_with_batch(&pool, &snap, sites.clone(), true, batch_size).await;
        outcomes.push((
            counts.rows_read,
            counts.inserted,
            counts.updated,
            counts.expired,
            network_site_rows(&pool).await,
            count(&pool, "operators").await,
        ));
    }

    assert_eq!(outcomes[0], outcomes[1], "batch size 1 and 2 must agree");
    assert_eq!(outcomes[0], outcomes[2], "batch sizes must not change rows");
    assert_eq!(outcomes[0].1, 3, "all three sites are new");
    assert_eq!(outcomes[0].5, 2, "two distinct operators are created");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_operator_is_created_once(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let counts = write_network_sites_with_batch(
        &pool,
        &snap,
        vec![
            network_site("SITE-1", "OP A"),
            network_site("SITE-2", "OP A"),
        ],
        false,
        500,
    )
    .await;

    assert_eq!(counts.inserted, 2);
    assert_eq!(count(&pool, "operators").await, 1);
    let operator_ids: Vec<Option<i32>> =
        sqlx::query_scalar("SELECT operator_id FROM network_sites ORDER BY site_ref")
            .fetch_all(&pool)
            .await
            .expect("network site operators are readable");
    assert_eq!(operator_ids.len(), 2);
    assert!(operator_ids[0].is_some());
    assert_eq!(
        operator_ids[0], operator_ids[1],
        "both sites share the one operator row"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operator_duplicate_names_are_deduped(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    // The unpadded and padded spellings trim to the same name. A single INSERT
    // with both would otherwise hit `ON CONFLICT DO UPDATE` twice.
    write_network_sites_with_batch(
        &pool,
        &snap,
        vec![
            network_site("SITE-1", "OP A"),
            network_site("SITE-2", "  OP A  "),
        ],
        false,
        500,
    )
    .await;

    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM operators")
        .fetch_all(&pool)
        .await
        .expect("operators are readable");
    assert_eq!(names, vec!["OP A".to_string()]);
    assert_eq!(count(&pool, "operators").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_expiry_is_set_based(pool: PgPool) {
    let first = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    write_network_sites_with_batch(
        &pool,
        &first,
        vec![
            network_site("SITE-1", "OP A"),
            network_site("SITE-2", "OP A"),
        ],
        true,
        500,
    )
    .await;

    let second = snapshot(
        Source::Gsm,
        "1075",
        "2026-02-01",
        "https://example.test/1075.zip",
    );
    let counts = write_network_sites_with_batch(
        &pool,
        &second,
        vec![network_site("SITE-1", "OP A")],
        true,
        500,
    )
    .await;

    assert_eq!(counts.expired, 1);
    let statuses: Vec<(Option<String>, String)> =
        sqlx::query_as("SELECT site_ref, status::text FROM network_sites ORDER BY site_ref")
            .fetch_all(&pool)
            .await
            .expect("network site statuses are readable");
    assert_eq!(
        statuses,
        vec![
            (Some("SITE-1".to_string()), "ACTIVE".to_string()),
            (Some("SITE-2".to_string()), "EXPIRED".to_string()),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_duplicate_within_batch_updates_once(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let first = network_site("SITE-1", "OP A");
    let mut last = first.clone();
    last.center_hz = Some(900_000_000);

    let counts = write_network_sites_with_batch(&pool, &snap, vec![first, last], false, 500).await;

    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 0, "the duplicate collapses before matching");
    assert_eq!(count(&pool, "network_sites").await, 1);
    let center_hz: Option<i64> = sqlx::query_scalar("SELECT center_hz FROM network_sites")
        .fetch_one(&pool)
        .await
        .expect("network site is readable");
    assert_eq!(center_hz, Some(900_000_000), "the last row wins");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_confirmed_dead_is_preserved(pool: PgPool) {
    let first_snapshot = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Gsm);
    site.permit_number = Some("GSM/DEAD/2020".to_string());
    site.operator_name = Some("MOBILE OPERATOR".to_string());
    site.band_min_hz = Some(880_000_000);
    site.band_max_hz = Some(915_000_000);
    site.center_hz = Some(897_500_000);
    site.location = Some(Coordinate::new(52.1, 21.0).expect("coordinate is valid"));
    site.location_name = Some("Warszawa".to_string());

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&first_snapshot).await.expect("run starts");
    let counts = writer
        .write_network_sites(&first_snapshot, run, vec![site.clone()], false)
        .await
        .expect("network site is written");
    writer.finish_run(run, counts).await.expect("run finishes");
    sqlx::query("UPDATE network_sites SET status = 'CONFIRMED_DEAD'")
        .execute(&pool)
        .await
        .expect("site is marked confirmed dead");

    let second_snapshot = snapshot(
        Source::Gsm,
        "1075",
        "2026-02-01",
        "https://example.test/1075.zip",
    );
    site.center_hz = Some(900_000_000);
    let run = writer
        .start_run(&second_snapshot)
        .await
        .expect("run starts");
    let counts = writer
        .write_network_sites(&second_snapshot, run, vec![site], false)
        .await
        .expect("changed network site is written");
    writer.finish_run(run, counts).await.expect("run finishes");

    let (status, center_hz): (String, Option<i64>) =
        sqlx::query_as("SELECT status::text, center_hz FROM network_sites")
            .fetch_one(&pool)
            .await
            .expect("network site is readable");
    assert_eq!(status, "CONFIRMED_DEAD");
    assert_eq!(center_hz, Some(900_000_000));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn reference_channels_upsert(pool: PgPool) {
    let snap = snapshot(
        Source::Pkp,
        "PKP_REFERENCE",
        "2026-01-01",
        "https://example.test/pkp_channels.csv",
    );
    let channel = ReferenceChannelRow {
        channel_group: "PKP".to_string(),
        channel_name: "R8".to_string(),
        freq_hz: 150_500_000,
        bandwidth_hz: Some(12_500),
        mode: Some("FM".to_string()),
        description: Some("PKP R8 primary channel".to_string()),
        geometry: None,
        line_ids: vec!["1".to_string(), "2".to_string()],
        source: Some("PLK".to_string()),
        source_url: Some("https://example.test/pkp_channels.csv".to_string()),
        license: Some("CC BY 4.0".to_string()),
        confidence: "MEDIUM".to_string(),
        valid_from: None,
        valid_to: None,
    };

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");
    let first = writer
        .write_reference_channels(&snap, run, vec![channel.clone()])
        .await
        .expect("channels are written");
    writer.finish_run(run, first).await.expect("run finishes");

    let run = writer.start_run(&snap).await.expect("run starts");
    let second = writer
        .write_reference_channels(&snap, run, vec![channel])
        .await
        .expect("channels are written");
    writer.finish_run(run, second).await.expect("run finishes");

    assert_eq!(first.inserted, 1);
    assert_eq!(second.inserted, 0);
    assert_eq!(count(&pool, "reference_channels").await, 1);

    let (name, line_ids, reviewed): (String, Vec<String>, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT channel_name, line_ids, reviewed_at FROM reference_channels")
            .fetch_one(&pool)
            .await
            .expect("reference channel is readable");
    assert_eq!(name, "R8");
    assert_eq!(line_ids, vec!["1".to_string(), "2".to_string()]);
    assert!(reviewed.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_without_record_id_refreshes_occurrence(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let mut parsed = parsed_station("NoRecord");
    parsed.sources[0].source_record_id = None;

    write_stations(&pool, &snap, vec![parsed.clone()], false).await;
    assert_eq!(count(&pool, "station_sources").await, 1);
    let occurrences: i32 = sqlx::query_scalar("SELECT occurrence_count FROM station_sources")
        .fetch_one(&pool)
        .await
        .expect("source row is readable");
    assert_eq!(occurrences, 1);

    let mut rerun = parsed;
    rerun.sources[0].occurrence_count = 2;
    write_stations(&pool, &snap, vec![rerun], false).await;

    assert_eq!(count(&pool, "station_sources").await, 1);
    let occurrences: i32 = sqlx::query_scalar("SELECT occurrence_count FROM station_sources")
        .fetch_one(&pool)
        .await
        .expect("source row is readable");
    assert_eq!(occurrences, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn changed_network_type_writes_diff(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Network")], false).await;

    let mut changed = parsed_station("Network");
    changed.station.network_type = Some("VHF".to_string());
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![changed], false).await;
    assert_eq!(counts.updated, 1);

    let (diff, after): (Value, Value) =
        sqlx::query_as("SELECT diff, after FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("modified history is readable");
    assert_eq!(diff["network_type"], json!("VHF"));
    assert_eq!(after["network_type"], json!("VHF"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn changed_operator_name_writes_diff(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Operator")], false).await;

    let mut changed = parsed_station("Operator");
    changed.station.operator_name = Some("OTHER OPERATOR".to_string());
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![changed], false).await;
    assert_eq!(counts.updated, 1);

    let (diff, after): (Value, Value) =
        sqlx::query_as("SELECT diff, after FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("modified history is readable");
    assert_eq!(diff["operator_name"], json!("OTHER OPERATOR"));
    assert_eq!(after["operator_name"], json!("OTHER OPERATOR"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn confirmed_dead_station_is_not_expired(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Dead")], true).await;

    sqlx::query("UPDATE stations SET status = 'CONFIRMED_DEAD'")
        .execute(&pool)
        .await
        .expect("station is marked confirmed dead");

    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, Vec::new(), true).await;
    assert_eq!(counts.expired, 0);

    let status: String = sqlx::query_scalar("SELECT status::text FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    assert_eq!(status, "CONFIRMED_DEAD");
    let expired_history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM station_history WHERE action = 'EXPIRED'")
            .fetch_one(&pool)
            .await
            .expect("history rows are readable");
    assert_eq!(expired_history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn confirmed_dead_station_and_channels_stay_terminal_on_source_update(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("DeadUpdate")], false).await;

    sqlx::query("UPDATE stations SET status = 'CONFIRMED_DEAD'")
        .execute(&pool)
        .await
        .expect("station is marked confirmed dead");
    sqlx::query("UPDATE station_channels SET status = 'CONFIRMED_DEAD'")
        .execute(&pool)
        .await
        .expect("channels are marked confirmed dead");

    let mut changed = parsed_station("DeadUpdate");
    changed.station.network_type = Some("VHF updated".to_string());
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations(&pool, &second, vec![changed], false).await;
    assert_eq!(counts.updated, 1);

    let (station_status, channel_status): (String, String) = sqlx::query_as(
        "SELECT s.status::text, c.status::text \
         FROM stations s JOIN station_channels c ON c.station_id = s.id",
    )
    .fetch_one(&pool)
    .await
    .expect("station and channel status are readable");
    assert_eq!(station_status, "CONFIRMED_DEAD");
    assert_eq!(channel_status, "CONFIRMED_DEAD");

    let (action, after): (String, Value) =
        sqlx::query_as("SELECT action::text, after FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("technical source change writes modified history");
    assert_eq!(action, "MODIFIED");
    assert_eq!(after["network_type"], json!("VHF updated"));
    assert_eq!(after["status"], json!("CONFIRMED_DEAD"));
    assert_eq!(after["channels"][0]["status"], json!("CONFIRMED_DEAD"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_write_does_not_poison_operator_cache(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");

    let mut bad = parsed_station("TooLong");
    bad.station.station_name = Some("x".repeat(300));
    bad.station.operator_name = Some("CACHE OPERATOR".to_string());
    let error = writer.write_stations(&snap, run, vec![bad], false).await;
    assert!(error.is_err(), "a 300-character station name must fail");

    let operators: i64 =
        sqlx::query_scalar("SELECT count(*) FROM operators WHERE name = 'CACHE OPERATOR'")
            .fetch_one(&pool)
            .await
            .expect("operators are readable");
    assert_eq!(
        operators, 0,
        "the failed transaction rolled the operator back"
    );

    let mut good = parsed_station("Good");
    good.station.operator_name = Some("CACHE OPERATOR".to_string());
    let counts = writer
        .write_stations(&snap, run, vec![good], false)
        .await
        .expect("retry after a rollback succeeds");
    assert_eq!(counts.inserted, 1);

    let operator_name: Option<String> = sqlx::query_scalar(
        "SELECT o.name FROM stations s JOIN operators o ON o.id = s.operator_id",
    )
    .fetch_one(&pool)
    .await
    .expect("station operator is readable");
    assert_eq!(operator_name.as_deref(), Some("CACHE OPERATOR"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_and_channel_state_history_use_snapshot_date(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &snap, vec![parsed_station("Alpha")], false).await;

    let live_id: Uuid = sqlx::query_scalar("SELECT id FROM stations")
        .fetch_one(&pool)
        .await
        .expect("station row is readable");
    let (station_id, snapshot_date, station_name, status): (
        Uuid,
        NaiveDate,
        Option<String>,
        String,
    ) = sqlx::query_as(
        "SELECT station_id, snapshot_date, station_name, status::text \
             FROM station_state_history",
    )
    .fetch_one(&pool)
    .await
    .expect("station state history is readable");
    assert_eq!(station_id, live_id);
    assert_eq!(snapshot_date, date("2026-01-01"));
    assert_eq!(station_name.as_deref(), Some("Alpha"));
    assert_eq!(status, "ACTIVE");

    let (channel_station_id, channel_date, freq_tx_hz): (Uuid, NaiveDate, i64) = sqlx::query_as(
        "SELECT station_id, snapshot_date, freq_tx_hz FROM station_channel_state_history",
    )
    .fetch_one(&pool)
    .await
    .expect("channel state history is readable");
    assert_eq!(channel_station_id, live_id);
    assert_eq!(channel_date, date("2026-01-01"));
    assert_eq!(freq_tx_hz, 448_687_500);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn state_history_records_each_ingested_snapshot(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &first, vec![parsed_station("Alpha")], false).await;

    let mut changed = parsed_station("Alpha");
    changed.station.data_quality = DataQuality::Medium;
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    write_stations(&pool, &second, vec![changed], false).await;

    let station_dates: Vec<NaiveDate> =
        sqlx::query_scalar("SELECT snapshot_date FROM station_state_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("station state history is readable");
    assert_eq!(station_dates, vec![date("2026-01-01"), date("2026-01-02")]);

    let qualities: Vec<String> =
        sqlx::query_scalar("SELECT data_quality::text FROM station_state_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("station state quality is readable");
    assert_eq!(qualities, vec!["HIGH".to_string(), "MEDIUM".to_string()]);

    let channel_dates: Vec<NaiveDate> =
        sqlx::query_scalar("SELECT snapshot_date FROM station_channel_state_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("channel state history is readable");
    assert_eq!(channel_dates, vec![date("2026-01-01"), date("2026-01-02")]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_site_state_history_uses_snapshot_date(pool: PgPool) {
    let snap = snapshot(
        Source::Gsm,
        "1075",
        "2026-01-01",
        "https://example.test/1075.zip",
    );

    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Gsm);
    site.source_record_id = Some("GSM/1".to_string());
    site.operator_name = Some("MOBILE OPERATOR".to_string());
    site.band_min_hz = Some(880_000_000);
    site.band_max_hz = Some(915_000_000);
    site.center_hz = Some(897_500_000);
    site.site_ref = Some("SITE-1".to_string());
    site.location = Some(Coordinate::new(52.1, 21.0).expect("coordinate is valid"));
    site.location_name = Some("Warszawa".to_string());

    let writer = DbWriter::new(pool.clone());
    let run = writer.start_run(&snap).await.expect("run starts");
    let counts = writer
        .write_network_sites(&snap, run, vec![site], true)
        .await
        .expect("sites are written");
    writer.finish_run(run, counts).await.expect("run finishes");

    let live_id: Uuid = sqlx::query_scalar("SELECT id FROM network_sites")
        .fetch_one(&pool)
        .await
        .expect("network site is readable");
    let (site_id, snapshot_date, center_hz, status): (Uuid, NaiveDate, Option<i64>, String) =
        sqlx::query_as(
            "SELECT site_id, snapshot_date, center_hz, status::text \
             FROM network_site_state_history",
        )
        .fetch_one(&pool)
        .await
        .expect("network site state history is readable");
    assert_eq!(site_id, live_id);
    assert_eq!(snapshot_date, date("2026-01-01"));
    assert_eq!(center_hz, Some(897_500_000));
    assert_eq!(status, "ACTIVE");

    let later = snapshot(
        Source::Gsm,
        "1075",
        "2026-02-01",
        "https://example.test/1075.zip",
    );
    let run = writer.start_run(&later).await.expect("run starts");
    let counts = writer
        .write_network_sites(&later, run, Vec::new(), true)
        .await
        .expect("sites are expired");
    writer.finish_run(run, counts).await.expect("run finishes");

    let dates: Vec<NaiveDate> =
        sqlx::query_scalar("SELECT snapshot_date FROM network_site_state_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("site state dates are readable");
    assert_eq!(dates, vec![date("2026-01-01"), date("2026-02-01")]);

    let status: String = sqlx::query_scalar(
        "SELECT status::text FROM network_site_state_history ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("latest site state is readable");
    assert_eq!(status, "EXPIRED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn load_station_state_preserves_channels_and_empty_lists(pool: PgPool) {
    // Characterization for the one-query `load_station_state` refactor: the
    // history payload must keep both persisted channels, every channel field,
    // and an explicit empty list for a station without channels.
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-09-30",
        "https://example.test/1070.zip",
    );

    let mut with_channels = parsed_station("TwoChannels");
    let mut first = with_channels.station.channels[0].clone();
    first.erp_dbw = Some(10.0);
    first.erp_watts = Some(10.0);
    first.antenna_height_agl = Some(25.0);
    first.azimuth_deg = Some(90.0);
    let mut second = first.clone();
    second.freq_tx_hz = 449_000_000;
    second.erp_dbw = Some(10.0);
    second.erp_watts = Some(10.0);
    second.antenna_height_agl = Some(25.0);
    second.azimuth_deg = Some(90.0);
    second.status = core_models::enums::StationStatus::Active;
    with_channels.station.channels = vec![first, second];

    let mut keys = vec![
        core_models::keys::channel_key(&with_channels.station.channels[0]),
        core_models::keys::channel_key(&with_channels.station.channels[1]),
    ];
    keys.sort();

    let mut without_channels = parsed_station("NoChannels");
    without_channels.station.channels.clear();

    write_stations(&pool, &snap, vec![with_channels, without_channels], false).await;

    let after: Value = sqlx::query_scalar(
        "SELECT h.after FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE s.station_name = $1 AND h.action = 'CREATED'",
    )
    .bind("TwoChannels")
    .fetch_one(&pool)
    .await
    .expect("created history for the two-channel station is readable");

    let channels = after["channels"]
        .as_array()
        .expect("after keeps a channels array");
    assert_eq!(channels.len(), 2);
    let actual_keys: Vec<&str> = channels
        .iter()
        .map(|channel| channel["channel_key"].as_str().expect("channel key"))
        .collect();
    assert_eq!(actual_keys, keys);

    let first_payload = &channels[0];
    assert_eq!(first_payload["freq_tx_hz"], json!(448_687_500_i64));
    assert_eq!(first_payload["modulation"], json!("FM"));
    assert_eq!(first_payload["erp_dbw"], json!(10.0));
    assert_eq!(first_payload["erp_watts"], json!(10.0));
    assert_eq!(first_payload["antenna_height_agl"], json!(25.0));
    assert_eq!(first_payload["azimuth_deg"], json!(90.0));
    assert_eq!(first_payload["status"], json!("ACTIVE"));

    let second_payload = &channels[1];
    assert_eq!(second_payload["freq_tx_hz"], json!(449_000_000_i64));
    assert_eq!(second_payload["status"], json!("ACTIVE"));

    let empty_after: Value = sqlx::query_scalar(
        "SELECT h.after FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE s.station_name = $1 AND h.action = 'CREATED'",
    )
    .bind("NoChannels")
    .fetch_one(&pool)
    .await
    .expect("created history for the channel-less station is readable");
    assert_eq!(empty_after["channels"], json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_sizes_match(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let base = vec![
        parsed_station("Alpha"),
        parsed_station("Beta"),
        parsed_station("Gamma"),
    ];
    let mut changed = base[1].clone();
    changed.station.data_quality = DataQuality::Medium;
    changed.station.channels[0].freq_tx_hz = 449_000_000;
    let update = vec![base[0].clone(), changed];

    let mut outcomes: Vec<StationBatchOutcome> = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_stations_and_operators(&pool).await;
        let (_, inserted) =
            write_stations_with_batch(&pool, &first, base.clone(), false, batch_size).await;
        let (_, updated) =
            write_stations_with_batch(&pool, &second, update.clone(), false, batch_size).await;
        outcomes.push((
            inserted,
            updated,
            station_rows(&pool).await,
            channel_rows(&pool).await,
            station_source_rows(&pool).await,
            history_actions(&pool).await,
            count(&pool, "operators").await,
        ));
    }

    assert_eq!(
        outcomes[0].0.inserted, 3,
        "the first snapshot creates three"
    );
    assert_eq!(outcomes[0].1.updated, 1, "only Beta changes");
    assert_eq!(outcomes[0].1.inserted, 0);
    assert_eq!(
        outcomes[0].5,
        vec!["CREATED", "CREATED", "CREATED", "MODIFIED"]
    );
    assert_eq!(outcomes[0].6, 1, "one operator row is shared");
    assert_eq!(outcomes[0], outcomes[1], "batch sizes 1 and 2 must agree");
    assert_eq!(outcomes[0], outcomes[2], "batch sizes must not change rows");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_handles_duplicate_business_key_across_chunks(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let alpha = parsed_station("Alpha");
    let mut alpha_changed = alpha.clone();
    alpha_changed.station.data_quality = DataQuality::Medium;
    alpha_changed.station.channels[0].freq_tx_hz = 449_000_000;
    let beta = parsed_station("Beta");

    // Chunk 1 is Alpha/Beta; chunk 2 repeats Alpha with a new channel. The
    // seen-channel table accumulates, so the first chunk's channel stays active.
    let (_, counts) =
        write_stations_with_batch(&pool, &snap, vec![alpha, beta, alpha_changed], true, 2).await;

    assert_eq!(counts.inserted, 2);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.expired, 0);
    assert_eq!(count(&pool, "stations").await, 2);
    assert_eq!(count(&pool, "station_channels").await, 3);

    let quality: String =
        sqlx::query_scalar("SELECT data_quality::text FROM stations WHERE station_name = 'Alpha'")
            .fetch_one(&pool)
            .await
            .expect("Alpha quality is readable");
    assert_eq!(
        quality, "MEDIUM",
        "the last occurrence wins the station row"
    );

    let alpha_channels: Vec<(i64, String)> = sqlx::query_as(
        "SELECT c.freq_tx_hz, c.status::text \
         FROM station_channels c JOIN stations s ON s.id = c.station_id \
         WHERE s.station_name = 'Alpha' ORDER BY c.freq_tx_hz",
    )
    .fetch_all(&pool)
    .await
    .expect("Alpha channels are readable");
    assert_eq!(
        alpha_channels,
        vec![
            (448_687_500, "ACTIVE".to_string()),
            (449_000_000, "ACTIVE".to_string()),
        ],
        "a repeated station must not expire channels from an earlier chunk"
    );

    assert_eq!(
        history_actions(&pool).await,
        vec!["CREATED", "CREATED", "MODIFIED"]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_duplicate_within_batch_updates_once(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let first = parsed_station("Alpha");
    let mut second = first.clone();
    second.station.data_quality = DataQuality::Medium;

    let (_, counts) =
        write_stations_with_batch(&pool, &snap, vec![first, second], false, 500).await;

    assert_eq!(counts.inserted, 1, "the duplicate collapses before insert");
    assert_eq!(counts.updated, 0, "the duplicate is not an update");
    assert_eq!(counts.expired, 0);
    assert_eq!(count(&pool, "stations").await, 1);
    assert_eq!(count(&pool, "station_history").await, 1);

    let (action, after): (String, Value) =
        sqlx::query_as("SELECT action::text, after FROM station_history")
            .fetch_one(&pool)
            .await
            .expect("history is readable");
    assert_eq!(action, "CREATED");
    assert_eq!(after["data_quality"], json!("MEDIUM"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_preserves_null_operator_location_and_source_identity(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );

    let blank = |name: &str| {
        let mut parsed = parsed_station(name);
        parsed.station.operator_name = None;
        parsed.station.location = None;
        parsed.station.location_precision = LocationPrecision::Unknown;
        parsed.station.source_record_id = None;
        for source in &mut parsed.sources {
            source.source_record_id = None;
        }
        parsed
    };

    write_stations_with_batch(
        &pool,
        &snap,
        vec![blank("NullOne"), blank("NullTwo")],
        false,
        1,
    )
    .await;

    let rows: Vec<NullIdentityRow> = sqlx::query_as(
        "SELECT s.station_name, s.operator_id, s.location IS NULL, \
                s.source_record_id, src.source_record_id \
         FROM stations s JOIN station_sources src ON src.station_id = s.id \
         ORDER BY s.station_name",
    )
    .fetch_all(&pool)
    .await
    .expect("station and source identities are readable");
    assert_eq!(rows.len(), 2);
    for (name, operator_id, location_is_null, station_record_id, source_record_id) in rows {
        assert_eq!(operator_id, None, "{name:?} keeps a NULL operator");
        assert!(location_is_null, "{name:?} keeps a NULL location");
        assert_eq!(
            station_record_id, None,
            "{name:?} keeps a NULL station source record"
        );
        assert_eq!(
            source_record_id, None,
            "{name:?} keeps a NULL source record identity"
        );
    }
    assert_eq!(count(&pool, "operators").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_channels_and_sources_match_per_row(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );

    let mut one = station_with_channels("Multi", &[448_000_000, 448_500_000, 449_000_000]);
    let mut two = station_with_channels("MultiTwo", &[447_000_000, 447_500_000, 448_000_000]);
    for parsed in [&mut one, &mut two] {
        let name = parsed
            .station
            .station_name
            .clone()
            .expect("test station has a name");
        let mut extra = parsed.sources[0].clone();
        extra.source_record_id = Some(format!("RRL/{name}/b"));
        extra.raw = json!({"name": name, "variant": "b"});
        parsed.sources.push(extra);
    }

    write_stations_with_batch(&pool, &snap, vec![one.clone(), two.clone()], false, 2).await;

    assert_eq!(count(&pool, "stations").await, 2);
    assert_eq!(count(&pool, "station_channels").await, 6);
    assert_eq!(count(&pool, "station_sources").await, 4);

    let mut expected_channels = Vec::new();
    let mut expected_sources = Vec::new();
    for parsed in [&one, &two] {
        let name = parsed
            .station
            .station_name
            .clone()
            .expect("test station has a name");
        for channel in &parsed.station.channels {
            expected_channels.push((
                name.clone(),
                keys::channel_key(channel),
                keys::channel_row_hash(channel),
            ));
        }
        for source in &parsed.sources {
            expected_sources.push((
                name.clone(),
                source.source_type.as_str().to_string(),
                source.source_record_id.clone(),
                keys::source_row_hash(source),
            ));
        }
    }
    expected_channels.sort();
    expected_sources.sort();

    let actual_channels: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT s.station_name, c.channel_key::text, c.row_hash::text \
         FROM station_channels c JOIN stations s ON s.id = c.station_id \
         ORDER BY s.station_name, c.channel_key",
    )
    .fetch_all(&pool)
    .await
    .expect("channels are readable");
    assert_eq!(actual_channels, expected_channels);

    let actual_sources: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT s.station_name, src.source_type, src.source_record_id, src.row_hash::text \
         FROM station_sources src JOIN stations s ON s.id = src.station_id \
         ORDER BY s.station_name, src.source_type, src.source_record_id",
    )
    .fetch_all(&pool)
    .await
    .expect("sources are readable");
    assert_eq!(actual_sources, expected_sources);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn channel_duplicate_within_batch_updates_once(pool: PgPool) {
    let snap = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let mut parsed = parsed_station("ChannelDup");
    let mut first = parsed.station.channels[0].clone();
    first.emission_code = Some("11K0F3E".to_string());
    let mut second = first.clone();
    second.emission_code = Some("16K0F3E".to_string());
    parsed.station.channels = vec![first, second];

    write_stations_with_batch(&pool, &snap, vec![parsed], false, 500).await;

    assert_eq!(count(&pool, "station_channels").await, 1);
    let emission_code: Option<String> =
        sqlx::query_scalar("SELECT emission_code FROM station_channels")
            .fetch_one(&pool)
            .await
            .expect("channel emission code is readable");
    assert_eq!(
        emission_code.as_deref(),
        Some("16K0F3E"),
        "the last duplicate channel wins"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_history_batch_matches_per_row(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let base = vec![
        parsed_station("Alpha"),
        parsed_station("Beta"),
        parsed_station("Gamma"),
    ];
    let mut changed = base[1].clone();
    changed.station.data_quality = DataQuality::Medium;
    let update = vec![base[0].clone(), changed];

    let mut outcomes = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_stations_and_operators(&pool).await;
        write_stations_with_batch(&pool, &first, base.clone(), false, batch_size).await;
        write_stations_with_batch(&pool, &second, update.clone(), false, batch_size).await;
        outcomes.push(history_rows(&pool).await);
    }

    assert_eq!(outcomes[0], outcomes[1], "batch sizes 1 and 2 must agree");
    assert_eq!(
        outcomes[0], outcomes[2],
        "batch sizes must not change history"
    );
    assert_eq!(
        outcomes[0]
            .iter()
            .map(|(_, action, _, _, _)| action.as_str())
            .collect::<Vec<_>>(),
        vec!["CREATED", "CREATED", "CREATED", "MODIFIED"],
        "an unchanged row writes no history"
    );

    let (_, _, before, after, diff) = outcomes[0]
        .iter()
        .find(|(_, action, _, _, _)| action == "MODIFIED")
        .expect("Beta has modified history");
    let before = before
        .as_ref()
        .expect("modified history has a before state");
    assert_eq!(before["status"], json!("ACTIVE"));
    assert_eq!(after["status"], json!("ACTIVE"));
    assert_eq!(diff["data_quality"], json!("MEDIUM"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_reactivates_expired_station_with_history(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations_with_batch(&pool, &first, vec![parsed_station("Alpha")], false, 2).await;

    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, expired) = write_stations_with_batch(&pool, &second, Vec::new(), true, 2).await;
    assert_eq!(expired.expired, 1);

    let third = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-03",
        "https://example.test/1070.zip",
    );
    let (_, counts) =
        write_stations_with_batch(&pool, &third, vec![parsed_station("Alpha")], true, 2).await;
    assert_eq!(counts.inserted, 0);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.expired, 0);

    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action::text FROM station_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("history actions are readable");
    assert_eq!(actions, vec!["CREATED", "EXPIRED", "REACTIVATED"]);

    let (before, after): (Option<Value>, Value) =
        sqlx::query_as("SELECT before, after FROM station_history WHERE action = 'REACTIVATED'")
            .fetch_one(&pool)
            .await
            .expect("reactivation history is readable");
    assert_eq!(
        before.expect("reactivation has a before")["status"],
        "EXPIRED"
    );
    assert_eq!(after["status"], "ACTIVE");
    assert_eq!(after["channels"][0]["status"], "ACTIVE");

    let (station_status, channel_status): (String, String) = sqlx::query_as(
        "SELECT s.status::text, c.status::text \
         FROM stations s JOIN station_channels c ON c.station_id = s.id",
    )
    .fetch_one(&pool)
    .await
    .expect("station and channel statuses are readable");
    assert_eq!(station_status, "ACTIVE");
    assert_eq!(channel_status, "ACTIVE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_batch_preserves_confirmed_dead(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations_with_batch(
        &pool,
        &first,
        vec![parsed_station("DeadBatch"), parsed_station("AliveBatch")],
        false,
        2,
    )
    .await;

    let dead_id: Uuid =
        sqlx::query_scalar("SELECT id FROM stations WHERE station_name = 'DeadBatch'")
            .fetch_one(&pool)
            .await
            .expect("dead station id is readable");
    sqlx::query("UPDATE stations SET status = 'CONFIRMED_DEAD' WHERE id = $1")
        .bind(dead_id)
        .execute(&pool)
        .await
        .expect("station is marked confirmed dead");
    sqlx::query("UPDATE station_channels SET status = 'CONFIRMED_DEAD' WHERE station_id = $1")
        .bind(dead_id)
        .execute(&pool)
        .await
        .expect("channels are marked confirmed dead");

    let mut changed = parsed_station("DeadBatch");
    changed.station.network_type = Some("VHF updated".to_string());
    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) = write_stations_with_batch(
        &pool,
        &second,
        vec![changed, parsed_station("AliveBatch")],
        true,
        1,
    )
    .await;
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.expired, 0);

    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT s.station_name, s.status::text, c.status::text \
         FROM stations s JOIN station_channels c ON c.station_id = s.id \
         ORDER BY s.station_name",
    )
    .fetch_all(&pool)
    .await
    .expect("station and channel statuses are readable");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        ("AliveBatch".into(), "ACTIVE".into(), "ACTIVE".into())
    );
    assert_eq!(
        rows[1],
        (
            "DeadBatch".into(),
            "CONFIRMED_DEAD".into(),
            "CONFIRMED_DEAD".into()
        )
    );

    let (action, after): (String, Value) =
        sqlx::query_as("SELECT action::text, after FROM station_history WHERE action = 'MODIFIED'")
            .fetch_one(&pool)
            .await
            .expect("confirmed-dead update history is readable");
    assert_eq!(action, "MODIFIED");
    assert_eq!(after["network_type"], json!("VHF updated"));
    assert_eq!(after["status"], json!("CONFIRMED_DEAD"));
    assert_eq!(after["channels"][0]["status"], json!("CONFIRMED_DEAD"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn expire_stations_batch_matches_per_row(pool: PgPool) {
    let seed = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let expire = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let base = vec![
        parsed_station("ExpireA"),
        parsed_station("ExpireB"),
        parsed_station("ExpireC"),
        parsed_station("ExpireD"),
    ];

    let mut outcomes: Vec<ExpiryOutcome> = Vec::new();
    for batch_size in [1, 2, 500] {
        clear_stations_and_operators(&pool).await;
        let (_, seeded) =
            write_stations_with_batch(&pool, &seed, base.clone(), false, batch_size).await;
        let (_, expired) =
            write_stations_with_batch(&pool, &expire, Vec::new(), true, batch_size).await;

        let stations: Vec<(String, String)> =
            sqlx::query_as("SELECT station_name, status::text FROM stations ORDER BY station_name")
                .fetch_all(&pool)
                .await
                .expect("station statuses are readable");
        let channels: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT s.station_name, c.channel_key::text, c.status::text \
             FROM station_channels c JOIN stations s ON s.id = c.station_id \
             ORDER BY s.station_name, c.channel_key",
        )
        .fetch_all(&pool)
        .await
        .expect("channel statuses are readable");
        outcomes.push((
            seeded,
            expired,
            stations,
            channels,
            history_rows(&pool).await,
        ));
    }

    assert_eq!(outcomes[0].0.inserted, 4);
    assert_eq!(outcomes[0].1.expired, 4);
    assert!(
        outcomes[0].2.iter().all(|(_, status)| status == "EXPIRED"),
        "every missing station is expired"
    );
    assert!(
        outcomes[0]
            .3
            .iter()
            .all(|(_, _, status)| status == "EXPIRED"),
        "every channel of a missing station is expired"
    );
    assert_eq!(
        outcomes[0]
            .4
            .iter()
            .filter(|(_, action, _, _, _)| action == "EXPIRED")
            .count(),
        4
    );
    assert_eq!(outcomes[0], outcomes[1], "batch sizes 1 and 2 must agree");
    assert_eq!(
        outcomes[0], outcomes[2],
        "batch sizes must not change expiry"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn expire_stations_batch_keeps_seen_stations(pool: PgPool) {
    let first = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    write_stations_with_batch(
        &pool,
        &first,
        vec![parsed_station("Seen"), parsed_station("Missing")],
        false,
        2,
    )
    .await;

    let second = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let (_, counts) =
        write_stations_with_batch(&pool, &second, vec![parsed_station("Seen")], true, 1).await;
    assert_eq!(counts.updated, 0);
    assert_eq!(counts.expired, 1);

    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.station_name, s.status::text \
         FROM stations s ORDER BY s.station_name",
    )
    .fetch_all(&pool)
    .await
    .expect("station statuses are readable");
    assert_eq!(
        statuses,
        vec![
            ("Missing".to_string(), "EXPIRED".to_string()),
            ("Seen".to_string(), "ACTIVE".to_string()),
        ]
    );

    let channel_statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.station_name, c.status::text \
         FROM station_channels c JOIN stations s ON s.id = c.station_id \
         ORDER BY s.station_name",
    )
    .fetch_all(&pool)
    .await
    .expect("channel statuses are readable");
    assert_eq!(
        channel_statuses,
        vec![
            ("Missing".to_string(), "EXPIRED".to_string()),
            ("Seen".to_string(), "ACTIVE".to_string()),
        ]
    );

    let expired: Vec<String> = sqlx::query_scalar(
        "SELECT s.station_name FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE h.action = 'EXPIRED'",
    )
    .fetch_all(&pool)
    .await
    .expect("expiry history is readable");
    assert_eq!(expired, vec!["Missing".to_string()]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_writer_reports_progress_before_finish(pool: PgPool) {
    let seed = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-01",
        "https://example.test/1070.zip",
    );
    let alpha = parsed_station("ProgressAlpha");
    let beta = parsed_station("ProgressBeta");
    let gamma = parsed_station("ProgressGamma");
    write_stations_with_batch(
        &pool,
        &seed,
        vec![alpha.clone(), beta.clone(), gamma.clone()],
        false,
        500,
    )
    .await;

    let later = snapshot(
        Source::Rrl,
        "1070",
        "2026-01-02",
        "https://example.test/1070.zip",
    );
    let writer = DbWriter::new(pool.clone());
    let run_id = writer.start_run(&later).await.expect("run starts");
    let writer = writer.with_progress(uke_ingestor::progress::ProgressReporter::new(
        pool.clone(),
        run_id,
        "RRL",
    ));

    let mut changed = beta;
    changed.station.data_quality = DataQuality::Medium;
    let counts = writer
        .write_stations(
            &later,
            run_id,
            vec![alpha, changed, parsed_station("ProgressDelta")],
            true,
        )
        .await
        .expect("stations are written");
    assert_eq!(counts.inserted, 1);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.expired, 1);

    let (status, processed, inserted, updated, expired): (String, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT status, rows_processed, rows_inserted, rows_updated, rows_expired \
             FROM ingest_runs WHERE id = $1",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .expect("run progress is readable");
    assert_eq!(status, "RUNNING", "progress is visible before finish_run");
    assert_eq!(
        (processed, inserted, updated, expired),
        (3, 1, 1, 1),
        "the station writer flushes its batch and expiry counters"
    );
}
