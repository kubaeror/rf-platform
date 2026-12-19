//! End-to-end OpenCelliD worker tests against a loopback mock and PostGIS.
//! The live `opencellid.org` host is never contacted and the token is fake.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test opencellid_run -- --ignored`

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::Value;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::opencellid;
use worker_runtime::{WorkerSource, load_policy};

const TEST_TOKEN: &str = "fixture-token-not-real";
const LAST_MODIFIED: &str = "Sat, 06 Dec 2026 02:30:00 GMT";
const ETAG: &str = "\"cells-v1\"";

// ---------------------------------------------------------------------------
// Loopback HTTP mock
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    body: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
}

impl MockReply {
    fn gzip(body: Vec<u8>, etag: &str, last_modified: &str) -> Self {
        Self {
            status: "200 OK",
            body,
            etag: Some(etag.to_string()),
            last_modified: Some(last_modified.to_string()),
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            etag: None,
            last_modified: None,
        }
    }

    fn not_modified() -> Self {
        Self::status("304 Not Modified")
    }
}

struct MockOpenCellId {
    base_url: String,
    default: Arc<Mutex<MockReply>>,
    queued: Arc<Mutex<VecDeque<MockReply>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockOpenCellId {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockOpenCellId {
    async fn start(default: MockReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let default = Arc::new(Mutex::new(default));
        let queued = Arc::new(Mutex::new(VecDeque::new()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_default = default.clone();
        let shared_queued = queued.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_default = shared_default.clone();
                let shared_queued = shared_queued.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request);

                    let queued = shared_queued.lock().await.pop_front();
                    let reply = match queued {
                        Some(reply) => reply,
                        None => shared_default.lock().await.clone(),
                    };
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/gzip\r\nContent-Length: {}\r\nConnection: close\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    if let Some(etag) = reply.etag {
                        head.push_str(&format!("ETag: {etag}\r\n"));
                    }
                    if let Some(last_modified) = reply.last_modified {
                        head.push_str(&format!("Last-Modified: {last_modified}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}/ocid/downloads?type=mcc&file=260.csv.gz"),
            default,
            queued,
            requests,
            task,
        }
    }

    async fn push_front(&self, reply: MockReply) {
        self.queued.lock().await.push_front(reply);
    }

    async fn set_default(&self, reply: MockReply) {
        *self.default.lock().await = reply;
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                decoded.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn query_param(request: &str, key: &str) -> Option<String> {
    let target = request.lines().next()?.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name) == key {
            return Some(percent_decode(value));
        }
    }
    None
}

fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

// ---------------------------------------------------------------------------
// Generated snapshot (the checked-in 10-row fixture is used by the parser
// tests; the guard requires at least 25,000 valid rows, so DB tests generate
// a complete synthetic headerless Poland export)
// ---------------------------------------------------------------------------

fn radio_for(index: usize) -> &'static str {
    ["GSM", "UMTS", "LTE", "NR", "CDMA"][index % 5]
}

fn unit_for(index: usize) -> String {
    match radio_for(index) {
        "GSM" | "CDMA" => String::new(),
        _ => format!("{}", 100 + index % 200),
    }
}

fn mnc_for(index: usize) -> usize {
    1 + index % 3
}

fn lac_for(index: usize) -> usize {
    10_000 + index / 1_000
}

fn cid_for(index: usize) -> usize {
    100_000 + index
}

fn external_id(index: usize) -> String {
    let radio = radio_for(index);
    let mnc = mnc_for(index);
    let lac = lac_for(index);
    let cid = cid_for(index);
    let unit = unit_for(index);
    if unit.is_empty() {
        format!("{radio}:260:{mnc}:{lac}:{cid}")
    } else {
        format!("{radio}:260:{mnc}:{lac}:{cid}:{unit}")
    }
}

fn csv_row(index: usize) -> String {
    let radio = radio_for(index);
    let mnc = mnc_for(index);
    let lac = lac_for(index);
    let cid = cid_for(index);
    let unit = unit_for(index);
    let (lon, lat) = if index.is_multiple_of(1_000) {
        (0.0, 0.0)
    } else {
        (
            13.5 + (index % 1_000) as f64 * 0.01,
            49.0 + ((index / 1_000) % 500) as f64 * 0.01,
        )
    };
    let range_m = 100 + index % 5_000;
    let samples = 1 + index % 50;
    let created = 1_577_836_800 + index as i64;
    let updated = 1_764_982_200 + index as i64;
    format!(
        "{radio},260,{mnc},{lac},{cid},{unit},{lon:.4},{lat:.4},{range_m},{samples},1,{created},{updated},0"
    )
}

fn snapshot(count: usize, exclude: Option<usize>) -> String {
    // The real country export is headerless: the first record is a data row.
    let mut csv = String::with_capacity(count * 100);
    for index in 0..count {
        if exclude == Some(index) {
            continue;
        }
        csv.push_str(&csv_row(index));
        csv.push('\n');
    }
    csv
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(text.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

// ---------------------------------------------------------------------------
// Database helpers
// ---------------------------------------------------------------------------

async fn configure_source(pool: &PgPool, base_url: &str) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 20
         WHERE key = 'OPENCELLID'",
    )
    .bind(base_url)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "the OPENCELLID source row must exist");
}

async fn configure_worker_endpoint(pool: &PgPool, endpoint: &str) {
    let updated =
        sqlx::query("UPDATE worker_catalog SET endpoint = $1 WHERE worker = 'opencellid'")
            .bind(endpoint)
            .execute(pool)
            .await
            .unwrap()
            .rows_affected();
    assert_eq!(updated, 1, "the opencellid worker row must exist");
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = NULL, refresh_interval_secs = 0, daily_budget = 20
         WHERE key = 'OPENCELLID'",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn run_worker(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let policy = load_policy(pool, opencellid::SOURCE).await?;
    opencellid::run_with_key(pool, &policy, TEST_TOKEN).await
}

async fn counts(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE active) FROM cell_sites")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn install_write_guards(pool: &PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_opencellid_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'OpenCelliD worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_broadcast_transmitters_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_transmitters FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_amateur_nodes_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_nodes FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_amateur_talkgroups_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_talkgroups FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_external_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_sites FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_external_airports_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_airports FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_external_maritime_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_maritime_features FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();
         CREATE TRIGGER reject_infra_atlas_probe_write BEFORE INSERT OR UPDATE OR DELETE
             ON infra_atlas_probe FOR EACH ROW EXECUTE FUNCTION reject_opencellid_write();",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[derive(sqlx::FromRow)]
struct CellRowDb {
    radio: String,
    mcc: i16,
    mnc: Option<i16>,
    lac: Option<i64>,
    cid: Option<i64>,
    pci_psc: Option<i32>,
    longitude: Option<f64>,
    latitude: Option<f64>,
    range_m: Option<i32>,
    samples: Option<i32>,
    first_seen_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
    active: bool,
    license: String,
    attribution: String,
    raw: Value,
}

async fn cell_row(pool: &PgPool, external_id: &str) -> CellRowDb {
    sqlx::query_as(
        "SELECT radio, mcc, mnc, lac, cid, pci_psc,
                ST_X(location::geometry) AS longitude,
                ST_Y(location::geometry) AS latitude,
                range_m, samples, first_seen_at, updated_at, fetched_at, active,
                license, attribution, raw
         FROM cell_sites
         WHERE source_key = $1 AND external_id = $2",
    )
    .bind(opencellid::SOURCE)
    .bind(external_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct SourceSeed {
    enabled: bool,
    license_status: String,
    auth_mode: String,
    api_key_env: Option<String>,
    daily_budget: Option<i32>,
    refresh_interval_secs: Option<i32>,
    stale_after_secs: Option<i32>,
    category: String,
    license: Option<String>,
    attribution: Option<String>,
    data_freshness: String,
}

#[derive(sqlx::FromRow)]
struct WorkerIdentity {
    source_key: Option<String>,
    category: String,
    data_category: String,
    worker_kind: String,
    fetch_mode: String,
    deployment_kind: String,
    health_mode: String,
}

#[derive(sqlx::FromRow)]
struct WorkerEndpoint {
    endpoint: Option<String>,
    schedule: Option<String>,
    enabled: bool,
    needs_network: bool,
    needs_secrets: bool,
    secret_env_prefix: Option<String>,
    retention_days: Option<i32>,
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn opencellid_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: SourceSeed = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, api_key_env, daily_budget,
                refresh_interval_secs, stale_after_secs, category, license,
                attribution, data_freshness
         FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("OPENCELLID source row");
    assert!(source.enabled, "OPENCELLID is enabled");
    assert_eq!(source.license_status, "approved");
    assert_eq!(source.auth_mode, "FREE_ACCOUNT");
    assert_eq!(source.api_key_env.as_deref(), Some("OPENCELLID_API_KEY"));
    assert_eq!(source.daily_budget, Some(2), "two downloads per day");
    assert_eq!(
        source.refresh_interval_secs,
        Some(3_600),
        "hourly retry gate under the daily cap"
    );
    assert_eq!(source.stale_after_secs, Some(172_800));
    assert_eq!(source.category, "CELLULAR");
    assert_eq!(source.license.as_deref(), Some(opencellid::LICENSE));
    assert_eq!(source.attribution.as_deref(), Some(opencellid::ATTRIBUTION));
    assert_eq!(source.data_freshness, "DAILY");

    let identity: WorkerIdentity = sqlx::query_as(
        "SELECT source_key, category, data_category, worker_kind, fetch_mode,
                deployment_kind, health_mode
         FROM worker_catalog WHERE worker = 'opencellid'",
    )
    .fetch_one(&pool)
    .await
    .expect("opencellid worker row");
    assert_eq!(identity.source_key.as_deref(), Some("OPENCELLID"));
    assert_eq!(identity.category, "CELLULAR");
    assert_eq!(identity.data_category, "CELL_SITES");
    assert_eq!(identity.worker_kind, "BATCH_INGEST");
    assert_eq!(identity.fetch_mode, "HTTP_ZIP");
    assert_eq!(identity.deployment_kind, "service");
    assert_eq!(identity.health_mode, "interval");

    let worker: WorkerEndpoint = sqlx::query_as(
        "SELECT endpoint, schedule, enabled, needs_network, needs_secrets,
                secret_env_prefix, retention_days
         FROM worker_catalog WHERE worker = 'opencellid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        worker.endpoint.as_deref(),
        Some(opencellid::DEFAULT_ENDPOINT)
    );
    assert_eq!(worker.schedule.as_deref(), Some("86400s"));
    assert!(worker.enabled);
    assert!(worker.needs_network, "the worker needs network access");
    assert!(worker.needs_secrets, "the worker needs the token secret");
    assert_eq!(worker.secret_env_prefix.as_deref(), Some("OPENCELLID_"));
    assert_eq!(worker.retention_days, Some(730));

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("OPENCELLID freshness row");
    assert_eq!(freshness, "DAILY");

    assert_eq!(WorkerSource::OpenCellId.worker_name(), "opencellid");
    assert_eq!(WorkerSource::OpenCellId.source_key(), "OPENCELLID");
    assert_eq!(
        WorkerSource::OpenCellId.interval(),
        std::time::Duration::from_secs(86_400)
    );
    assert_eq!(
        WorkerSource::OpenCellId.retry_interval(),
        std::time::Duration::from_secs(3_600)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_catalog_endpoint_is_used_when_the_source_override_is_null(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::gzip(
        gzip(&snapshot(50_000, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    configure_worker_endpoint(&pool, &mock.base_url).await;

    let stats = run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 50_000);
    assert_eq!(counts(&pool).await, (50_000, 50_000));

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(
        query_param(&requests[0], "token").as_deref(),
        Some(TEST_TOKEN)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_snapshot_retries_then_upserts_every_cell_and_leaves_other_tables_untouched(
    pool: PgPool,
) {
    install_write_guards(&pool).await;
    let mock = MockOpenCellId::start(MockReply::gzip(
        gzip(&snapshot(50_000, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    configure_source(&pool, &mock.base_url).await;
    mock.push_front(MockReply::status("503 Service Unavailable"))
        .await;

    let stats = run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 50_000);
    assert_eq!(stats.changed, 50_000);
    assert!(!stats.skipped);

    assert_eq!(counts(&pool).await, (50_000, 50_000));

    let sample = cell_row(&pool, &external_id(3)).await;
    assert_eq!(sample.radio, "NR");
    assert_eq!(sample.mcc, 260);
    assert_eq!(sample.mnc, Some(1));
    assert_eq!(sample.lac, Some(10_000));
    assert_eq!(sample.cid, Some(100_003));
    assert_eq!(sample.pci_psc, Some(103));
    assert_eq!(sample.longitude, Some(13.53));
    assert_eq!(sample.latitude, Some(49.0));
    assert_eq!(sample.range_m, Some(103));
    assert_eq!(sample.samples, Some(4));
    assert_eq!(
        sample.first_seen_at,
        DateTime::from_timestamp(1_577_836_803, 0)
    );
    assert_eq!(
        sample.updated_at,
        DateTime::from_timestamp(1_764_982_203, 0)
    );
    assert!(sample.fetched_at >= sample.updated_at.unwrap());
    assert!(sample.active);
    assert_eq!(sample.license, opencellid::LICENSE);
    assert_eq!(sample.attribution, opencellid::ATTRIBUTION);
    let raw = sample.raw.as_str().expect("raw is a compact JSON string");
    assert_eq!(raw.split(',').count(), 14, "all CSV fields are retained");
    assert!(raw.starts_with("NR,260,1,10000,100003,103,"));
    assert!(!raw.contains(TEST_TOKEN));

    let no_location = cell_row(&pool, &external_id(0)).await;
    assert_eq!(no_location.radio, "GSM");
    assert_eq!(no_location.pci_psc, None);
    assert_eq!(no_location.longitude, None, "invalid coordinates stay NULL");
    assert_eq!(no_location.latitude, None);

    let (missing_license, missing_attribution): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE license <> $2),
                count(*) FILTER (WHERE attribution <> $3)
         FROM cell_sites WHERE source_key = $1",
    )
    .bind(opencellid::SOURCE)
    .bind(opencellid::LICENSE)
    .bind(opencellid::ATTRIBUTION)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(missing_license, 0);
    assert_eq!(missing_attribution, 0);

    let leaked_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM cell_sites WHERE raw::text LIKE '%' || $1 || '%'")
            .bind(TEST_TOKEN)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(leaked_rows, 0, "the token never reaches raw");
    let non_string_raw: i64 =
        sqlx::query_scalar("SELECT count(*) FROM cell_sites WHERE jsonb_typeof(raw) <> 'string'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        non_string_raw, 0,
        "raw stays compact instead of a 14-key map"
    );

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 2, "one 503, then one successful retry");
    for request in &requests {
        assert_eq!(
            header_value(request, "User-Agent").as_deref(),
            Some(opencellid::USER_AGENT_VALUE)
        );
        assert_eq!(query_param(request, "type").as_deref(), Some("mcc"));
        assert_eq!(query_param(request, "file").as_deref(), Some("260.csv.gz"));
        assert_eq!(query_param(request, "token").as_deref(), Some(TEST_TOKEN));
    }

    let cache: (String, String, Option<String>, Option<String>, i32) = sqlx::query_as(
        "SELECT request_key, status, etag, last_modified, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = $1",
    )
    .bind(opencellid::SOURCE)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, opencellid::CACHE_REQUEST_KEY);
    assert!(!cache.0.contains(TEST_TOKEN));
    assert_eq!(cache.1, "OK");
    assert_eq!(cache.2.as_deref(), Some(ETAG));
    assert_eq!(cache.3.as_deref(), Some(LAST_MODIFIED));
    assert_eq!(cache.4, 64);

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
    assert!(last_error.is_none());

    for (table, sql) in [
        ("stations", "SELECT count(*) FROM stations"),
        ("network_sites", "SELECT count(*) FROM network_sites"),
        (
            "broadcast_networks",
            "SELECT count(*) FROM broadcast_networks",
        ),
        ("broadcast_sites", "SELECT count(*) FROM broadcast_sites"),
        (
            "broadcast_transmitters",
            "SELECT count(*) FROM broadcast_transmitters",
        ),
        ("amateur_nodes", "SELECT count(*) FROM amateur_nodes"),
        (
            "amateur_talkgroups",
            "SELECT count(*) FROM amateur_talkgroups",
        ),
        ("external_sites", "SELECT count(*) FROM external_sites"),
        (
            "external_airports",
            "SELECT count(*) FROM external_airports",
        ),
        (
            "external_maritime_features",
            "SELECT count(*) FROM external_maritime_features",
        ),
        (
            "infra_atlas_probe",
            "SELECT count(*) FROM infra_atlas_probe",
        ),
    ] {
        let count: i64 = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "{table} remains untouched");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_twenty_five_thousand_rows_is_rejected_without_writes(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::gzip(
        gzip(&snapshot(24_999, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool)
        .await
        .expect_err("24,999 rows is below the snapshot floor");
    let message = format!("{error:#}");
    assert!(message.contains("25000"), "unexpected error: {message}");
    assert_eq!(counts(&pool).await, (0, 0));
    assert_eq!(mock.requests().await.len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_half_of_current_active_cells_is_rejected_without_writes(pool: PgPool) {
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, fetched_at, license, attribution)
         SELECT 'OPENCELLID', 'seed:' || value, 'GSM', 260,
                '2026-01-01T00:00:00Z'::timestamptz, 'seed', 'seed'
         FROM generate_series(1, 100001) AS value",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mock = MockOpenCellId::start(MockReply::gzip(
        gzip(&snapshot(50_000, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool)
        .await
        .expect_err("50,000 is below half of 100,001");
    assert!(
        format!("{error:#}").contains("half"),
        "unexpected error: {error:#}"
    );
    assert_eq!(counts(&pool).await, (100_001, 100_001));
    let newest: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM cell_sites")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(newest, DateTime::from_timestamp(1_767_225_600, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn not_modified_response_skips_writes_and_keeps_the_cached_headers(pool: PgPool) {
    fetch_runtime::record_success(
        &pool,
        opencellid::SOURCE,
        opencellid::CACHE_REQUEST_KEY,
        Utc::now(),
        Some("\"cached-etag\""),
        Some(LAST_MODIFIED),
        &"a".repeat(64),
    )
    .await
    .unwrap();

    let mock = MockOpenCellId::start(MockReply::not_modified()).await;
    configure_source(&pool, &mock.base_url).await;

    let result = run_worker(&pool).await.unwrap();
    assert!(result.is_none(), "304 is a skipped snapshot, not a write");
    assert_eq!(counts(&pool).await, (0, 0));

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(
        header_value(&requests[0], "If-None-Match").as_deref(),
        Some("\"cached-etag\"")
    );
    assert_eq!(
        header_value(&requests[0], "If-Modified-Since").as_deref(),
        Some(LAST_MODIFIED)
    );

    let cache: (String, Option<String>, Option<String>, i32) = sqlx::query_as(
        "SELECT status, etag, last_modified, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = $1 AND request_key = $2",
    )
    .bind(opencellid::SOURCE)
    .bind(opencellid::CACHE_REQUEST_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"cached-etag\""));
    assert_eq!(cache.2.as_deref(), Some(LAST_MODIFIED));
    assert_eq!(cache.3, 64, "the cached content hash is retained");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unauthorized_stops_until_next_day_without_repeating_the_request(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::status("401 Unauthorized")).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool).await.expect_err("401 must fail the run");
    let message = format!("{error:#}");
    assert!(message.contains("401"), "unexpected error: {message}");
    assert!(
        !message.contains(TEST_TOKEN),
        "the token must never appear in an error: {message}"
    );
    assert!(
        !message.contains("127.0.0.1"),
        "the token URL must never appear in an error: {message}"
    );

    let next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(opencellid::SOURCE)
    .bind(opencellid::CACHE_REQUEST_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    let next = next.expect("401 writes a next-day gate");
    assert!(
        next > Utc::now() + Duration::hours(23),
        "the gate is roughly a day out"
    );
    let budget_next: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget_next, Some(next));

    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(opencellid::SOURCE)
    .bind(opencellid::CACHE_REQUEST_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert_eq!(cache.1, Some(next));

    let stats = run_worker(&pool).await.unwrap().unwrap();
    assert!(stats.skipped, "the budget gate skips the next attempt");
    assert_eq!(
        mock.requests().await.len(),
        1,
        "no second request is made before the next day"
    );
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limit_stops_until_next_day_without_repeating_the_request(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::status("429 Too Many Requests")).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool).await.expect_err("429 must fail the run");
    let message = format!("{error:#}");
    assert!(message.contains("429"), "unexpected error: {message}");
    assert!(!message.contains(TEST_TOKEN));

    let next: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_cache WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    let next = next.expect("429 writes a next-day gate");
    assert!(next > Utc::now() + Duration::hours(23));

    let cache_status: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache_status, "RATE_LIMITED");

    let stats = run_worker(&pool).await.unwrap().unwrap();
    assert!(stats.skipped);
    assert_eq!(mock.requests().await.len(), 1);
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn http_200_json_rate_limit_is_detected_without_parsing(pool: PgPool) {
    let body = br#"{"status":"error","message":"RATE_LIMITED","help":"only allow 2 downloads per file, per day"}"#.to_vec();
    let mock = MockOpenCellId::start(MockReply {
        status: "200 OK",
        body,
        etag: None,
        last_modified: None,
    })
    .await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool)
        .await
        .expect_err("a JSON rate-limit body must fail the run");
    let message = format!("{error:#}");
    assert!(
        message.contains("RATE_LIMITED"),
        "unexpected error: {message}"
    );
    assert!(!message.contains(TEST_TOKEN));

    let cache_status: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache_status, "RATE_LIMITED");

    let next: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_cache WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    let next = next.expect("rate limit writes a next-midnight gate");
    assert!(next > Utc::now(), "the gate must be in the future");
    assert_eq!(next.format("%H:%M").to_string(), "00:05");
    assert!(
        next.date_naive() > Utc::now().date_naive(),
        "the gate must be on the next UTC day"
    );

    assert_eq!(counts(&pool).await, (0, 0));
    assert_eq!(mock.requests().await.len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn server_errors_retry_three_times_then_fail_without_partial_writes(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::status("503 Service Unavailable")).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_worker(&pool)
        .await
        .expect_err("three 503s exhaust the retry budget");
    let message = format!("{error:#}");
    assert!(message.contains("503"), "unexpected error: {message}");
    assert!(
        message.contains("3 attempts"),
        "the retry budget is reported: {message}"
    );
    assert_eq!(
        mock.requests().await.len(),
        3,
        "one initial request plus two retries"
    );
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_failure_never_leaks_the_token_or_url(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let base_url = format!("http://{address}/ocid/downloads?type=mcc&file=260.csv.gz");
    configure_source(&pool, &base_url).await;

    let error = run_worker(&pool)
        .await
        .expect_err("a closed loopback port fails the request");
    let message = format!("{error:#}");
    assert!(
        !message.contains(TEST_TOKEN),
        "the token must never appear in an error: {message}"
    );
    assert!(
        !message.contains(&address.to_string()),
        "the token URL must never appear in an error: {message}"
    );
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn absent_cell_is_deactivated_and_reactivated_without_deletion(pool: PgPool) {
    let mock = MockOpenCellId::start(MockReply::gzip(
        gzip(&snapshot(50_000, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    configure_source(&pool, &mock.base_url).await;

    run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await, (50_000, 50_000));
    let before = cell_row(&pool, &external_id(42)).await;
    assert!(before.active);

    // Swap cell 42 for cell 50000: exactly 50,000 valid rows remain, so the
    // 50,000-row floor and the half-of-current guard both pass.
    mock.set_default(MockReply::gzip(
        gzip(&snapshot(50_001, Some(42))),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    let second = run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 50_000);
    assert_eq!(counts(&pool).await, (50_001, 50_000));

    let removed = cell_row(&pool, &external_id(42)).await;
    assert!(
        !removed.active,
        "an absent cell is deactivated, not deleted"
    );
    assert_eq!(
        removed.fetched_at, before.fetched_at,
        "the last fetched timestamp is retained"
    );
    let added = cell_row(&pool, &external_id(50_000)).await;
    assert!(added.active);

    mock.set_default(MockReply::gzip(
        gzip(&snapshot(50_000, None)),
        ETAG,
        LAST_MODIFIED,
    ))
    .await;
    run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await, (50_001, 50_000));
    assert!(
        cell_row(&pool, &external_id(42)).await.active,
        "a returning cell is active again"
    );
    assert!(
        !cell_row(&pool, &external_id(50_000)).await.active,
        "the other absent cell is now inactive"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn identical_200_gzip_hash_skips_parse_and_changed_200_rewrites(pool: PgPool) {
    let body = gzip(&snapshot(50_000, None));
    let mock = MockOpenCellId::start(MockReply::gzip(body.clone(), ETAG, LAST_MODIFIED)).await;
    configure_source(&pool, &mock.base_url).await;

    let first = run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(first.seen, 50_000);
    assert_eq!(counts(&pool).await, (50_000, 50_000));
    let before: DateTime<Utc> = sqlx::query_scalar("SELECT max(fetched_at) FROM cell_sites")
        .fetch_one(&pool)
        .await
        .unwrap();

    let second = run_worker(&pool).await.unwrap();
    assert!(
        second.is_none(),
        "identical 200 gzip body is a no-op skipped snapshot"
    );
    assert_eq!(counts(&pool).await, (50_000, 50_000));
    let after: DateTime<Utc> = sqlx::query_scalar("SELECT max(fetched_at) FROM cell_sites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before, "identical CSV payload does not rewrite rows");
    let cache: (String, Option<String>, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, last_modified, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = $1 AND request_key = $2",
    )
    .bind(opencellid::SOURCE)
    .bind(opencellid::CACHE_REQUEST_KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some(ETAG));
    assert_eq!(cache.2.as_deref(), Some(LAST_MODIFIED));
    assert_eq!(cache.3, Some(64));

    mock.set_default(MockReply::gzip(
        gzip(&snapshot(50_001, None)),
        "\"cells-v2\"",
        LAST_MODIFIED,
    ))
    .await;
    let third = run_worker(&pool).await.unwrap().unwrap();
    assert_eq!(third.seen, 50_001);
    assert_eq!(counts(&pool).await, (50_001, 50_001));
    let cache: (String, Option<String>) =
        sqlx::query_as("SELECT status, etag FROM fetch_cache WHERE source_key = $1")
            .bind(opencellid::SOURCE)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"cells-v2\""));
}
