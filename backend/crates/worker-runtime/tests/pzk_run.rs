//! End-to-end PZK worker tests against a local mock server and a PostGIS
//! database. The live przemienniki.net export is never contacted.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test pzk_run -- --ignored`

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    body: Vec<u8>,
}

struct MockServer {
    base_url: String,
    response: Arc<Mutex<MockResponse>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockServer {
    async fn start(body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let response = Arc::new(Mutex::new(MockResponse {
            status: "200 OK",
            body,
        }));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_response = response.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_response = shared_response.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request);

                    let response = shared_response.lock().await.clone();
                    let head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        response.status,
                        response.body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&response.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            response,
            requests,
            task,
        }
    }

    async fn set_body(&self, body: Vec<u8>) {
        self.response.lock().await.body = body;
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

fn row(id: usize) -> Value {
    json!({
        "id": id.to_string(),
        "qra": format!("SR0T{id:04}"),
        "status": "1",
        "visible": "1",
        "deleted": "0",
        "qrg_tx": 438.5,
        "qrg_rx": 430.9,
        "mode": "1024",
        "qth": format!("Site {id}"),
        "country": "pl",
        "latitude": "52.0",
        "longitude": "21.0",
        "lat": "52.0",
        "lng": "21.0",
        "updated_at": "2026-12-01 10:00:00",
        "notes": if id == 1 { "Kontakt: przemiennik@sr3sn.pl" } else { "" },
    })
}

fn snapshot_from_rows(repeaters: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "generated": "2026-12-05 00:49:01",
        "masks": {
            "mode": [
                {"type": "mode", "mask": "4", "description": "FM"},
                {"type": "mode", "mask": "32", "description": "DSTAR/DV"},
                {"type": "mode", "mask": "1024", "description": "DMR"},
            ],
            "status": [{"type": "status", "mask": "1", "description": "działający"}],
        },
        "repeaters": repeaters,
    }))
    .unwrap()
}

fn snapshot(ids: impl IntoIterator<Item = usize>) -> Vec<u8> {
    snapshot_from_rows(ids.into_iter().map(row).collect())
}

async fn configure_source(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'PZK'",
    )
    .bind(format!("{base_url}/export/rpts.json"))
    .execute(pool)
    .await
    .unwrap();
}

async fn run_pzk(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::Pzk).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pzk_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, category, attribution
         FROM source_catalog WHERE key = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .expect("PZK source row");
    assert!(source.0, "PZK is enabled under the private-use exception");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 3600);
    assert_eq!(source.4, 2, "daily fetch budget");
    assert_eq!(source.5, "AMATEUR");
    assert_eq!(source.6, "Dane: przemienniki.net / PZK");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'pzk-repeaters'",
    )
    .fetch_one(&pool)
    .await
    .expect("pzk-repeaters worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "86400s");
    assert_eq!(worker.3, "https://przemienniki.net/export/rpts.json");
    assert!(worker.4);
    assert!(!worker.5, "PZK needs no secrets");

    let network: (String, String, bool) = sqlx::query_as(
        "SELECT source_key, attribution, enabled FROM amateur_networks
         WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .expect("PZK network row");
    assert_eq!(network.0, "PZK");
    assert_eq!(network.1, "Dane: przemienniki.net / PZK");
    assert!(network.2);
}

type NodeRow = (
    String,
    String,
    String,
    Vec<String>,
    Option<i64>,
    Option<i64>,
    Option<f64>,
    Option<f64>,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    Option<DateTime<Utc>>,
);

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_pzk_nodes_and_network_provenance(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 520);
    assert_eq!(stats.changed, 520);
    assert!(!stats.skipped);

    let node: NodeRow = sqlx::query_as(
        "SELECT network_id, external_id, callsign, modes, freq_hz, offset_hz,
                ST_Y(location::geometry), ST_X(location::geometry),
                country_code, status, source_key, license, attribution,
                confidence, last_seen_at
         FROM amateur_nodes
         WHERE network_id = 'PZK' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .expect("first PZK node");
    assert_eq!(node.0, "PZK");
    assert_eq!(node.1, "1");
    assert_eq!(node.2, "SR0T0001");
    assert_eq!(node.3, ["DMR"]);
    assert_eq!(node.4, Some(438_500_000));
    assert_eq!(node.5, Some(-7_600_000));
    assert!((node.6.unwrap() - 52.0).abs() < 1e-9);
    assert!((node.7.unwrap() - 21.0).abs() < 1e-9);
    assert_eq!(node.8, "PL");
    assert_eq!(node.9.as_deref(), Some("on_air"));
    assert_eq!(node.10, "PZK");
    assert_eq!(node.11, "PZK database rights (private/non-commercial only)");
    assert_eq!(node.12, "Dane: przemienniki.net / PZK");
    assert_eq!(node.13, "HIGH");
    assert!(node.14.is_some());

    let stored: (Value, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT raw, name, location_text FROM amateur_nodes
         WHERE network_id = 'PZK' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored.1.as_deref(), Some("Site 1"));
    assert_eq!(stored.2.as_deref(), Some("Site 1"));
    let raw = stored.0.as_object().expect("raw is an object");
    assert!(!raw.contains_key("notes"), "notes is never stored");
    assert!(
        !serde_json::to_string(&stored.0).unwrap().contains('@'),
        "contact emails never reach raw"
    );
    assert!(
        !serde_json::to_string(&stored.0)
            .unwrap()
            .contains("przemiennik@sr3sn.pl")
    );
    assert!(!stored.1.unwrap().contains('@'));
    assert!(!stored.2.unwrap().contains('@'));

    let network: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Value) = sqlx::query_as(
        "SELECT last_seen, fetched_at, metadata FROM amateur_networks
         WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(network.0.is_some());
    assert!(network.1.is_some());
    assert_eq!(network.2["generated"], "2026-12-05 00:49:01");
    assert_eq!(network.2["poland_rows"], 520);
    assert_eq!(network.2["geolocated_rows"], 520);
    assert_eq!(network.2["source_rows"], 520);
    assert_eq!(network.2["skipped_rows"], 0);

    let node_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(node_count, 520);

    let heartbeat: (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'pzk-repeaters'),
                (SELECT status FROM worker_runs WHERE worker = 'pzk-repeaters'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), "OK".to_string()));

    let freshness: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.0.is_some());
    assert!(freshness.1.is_none());

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /export/rpts.json "));
    assert!(
        requests[0].contains("user-agent: rf-platform-pzk/0.1"),
        "the PZK UA is exact: {}",
        requests[0]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent_and_refresh_network_timestamps(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;

    run_pzk(&pool).await.unwrap().unwrap();
    let first: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK')
         FROM amateur_networks WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    mock.set_body(snapshot_from_rows(
        (1..=520)
            .map(|id| {
                let mut row = row(id);
                row["updated_at"] = json!("2026-12-02 10:00:00");
                row
            })
            .collect(),
    ))
    .await;
    let second = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 520);
    assert_eq!(second.changed, 520);

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK')
         FROM amateur_networks WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.2, 520, "the unique upsert must not duplicate nodes");
    assert!(after.0 > first.0, "last_seen advances");
    assert!(after.1 > first.1, "fetched_at advances");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn optouts_are_deleted_and_never_reinserted(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();

    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('PZK', '1', 'test removal request')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_from_rows(
        (1..=520)
            .map(|id| {
                let mut row = row(id);
                row["updated_at"] = json!("2026-12-02 10:00:00");
                row
            })
            .collect(),
    ))
    .await;

    let stats = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 520);
    assert_eq!(stats.changed, 519, "the opted-out row is not written");

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 519);
    let opted_out: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'PZK' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(opted_out, 0, "an existing opted-out row is removed");

    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_optouts WHERE network_id = 'PZK' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1, "the opt-out record itself is retained");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn short_snapshot_aborts_and_preserves_existing_catalog(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();
    let before: (Option<DateTime<Utc>>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness WHERE source_key = 'PZK'),
                fetched_at FROM amateur_networks WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    mock.set_body(snapshot(1..=5)).await;
    let error = run_pzk(&pool)
        .await
        .expect_err("a five-row snapshot is not a complete PZK export");
    assert!(
        error.to_string().contains("below the 500-row minimum"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 520, "a short snapshot must not prune existing rows");

    let after: (Option<DateTime<Utc>>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness WHERE source_key = 'PZK'),
                fetched_at FROM amateur_networks WHERE network_id = 'PZK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.0, before.0, "last_success_at does not advance");
    assert_eq!(after.1, before.1, "the network row is not touched");

    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("below the 500-row minimum")),
        "the failure is recorded: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_guard_keeps_rows_when_snapshot_is_below_half(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=1_100)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();

    mock.set_body(snapshot(1..=520)).await;
    let stats = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 520);
    assert_eq!(stats.changed, 520);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        count, 1_100,
        "520 is below half of 1,100, so the prune guard keeps the catalog"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn complete_snapshot_prunes_rows_missing_from_the_export(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();

    mock.set_body(snapshot(1..=510)).await;
    run_pzk(&pool).await.unwrap().unwrap();

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        count, 510,
        "rows absent from a complete snapshot are pruned"
    );
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'PZK' AND external_id IN ('511', '520')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coordinate_fallback_and_missing_point_are_persisted(pool: PgPool) {
    let mut rows: Vec<Value> = (1..=520).map(row).collect();
    rows[0]["latitude"] = json!("0.000000");
    rows[0]["longitude"] = json!("0.000000");
    rows[0]["lat"] = json!("53.520833");
    rows[0]["lng"] = json!("19.791667");
    rows[1]["latitude"] = json!("0.000000");
    rows[1]["longitude"] = json!("0.000000");
    rows[1]["lat"] = json!("0.000000");
    rows[1]["lng"] = json!("0.000000");

    let mock = MockServer::start(snapshot_from_rows(rows)).await;
    configure_source(&pool, &mock.base_url).await;
    let stats = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 520);
    assert_eq!(stats.changed, 520);

    let fallback: (String, Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT confidence, ST_Y(location::geometry), ST_X(location::geometry)
         FROM amateur_nodes WHERE network_id = 'PZK' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fallback.0, "MEDIUM");
    assert!((fallback.1.unwrap() - 53.520833).abs() < 1e-9);
    assert!((fallback.2.unwrap() - 19.791667).abs() < 1e-9);

    let missing: (String, Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT confidence, ST_Y(location::geometry), ST_X(location::geometry)
         FROM amateur_nodes WHERE network_id = 'PZK' AND external_id = '2'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(missing.0, "LOW");
    assert_eq!(missing.1, None);
    assert_eq!(missing.2, None, "a node with no point is retained");

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 520, "unusable points do not drop rows");

    let metadata: Value =
        sqlx::query_scalar("SELECT metadata FROM amateur_networks WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(metadata["geolocated_rows"], 519);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn deduplicated_node_count_drives_stats_and_prune_guard(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=1_100)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();

    let mut ids: Vec<usize> = (1..=520).collect();
    ids.extend(1..=80);
    assert_eq!(ids.len(), 600, "the raw snapshot has 600 rows");
    mock.set_body(snapshot(ids)).await;

    let stats = run_pzk(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 520, "seen counts deduplicated nodes");
    assert_eq!(stats.changed, 520);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        count, 1_100,
        "520 deduplicated rows are below half of 1,100; raw 600 must not prune"
    );

    let metadata: Value =
        sqlx::query_scalar("SELECT metadata FROM amateur_networks WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(metadata["poland_rows"], 520);
    assert_eq!(metadata["source_rows"], 600);
    assert_eq!(metadata["skipped_rows"], 80);
    assert_eq!(metadata["geolocated_rows"], 520);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn never_writes_uke_or_c11_tables(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_amateur_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'amateur worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_amateur_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_amateur_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_amateur_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_amateur_write();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool)
        .await
        .expect("the PZK worker must not touch UKE or C11 tables")
        .expect("a run returns stats");

    for (table, sql) in [
        ("stations", "SELECT count(*) FROM stations"),
        ("network_sites", "SELECT count(*) FROM network_sites"),
        (
            "broadcast_networks",
            "SELECT count(*) FROM broadcast_networks",
        ),
        ("broadcast_sites", "SELECT count(*) FROM broadcast_sites"),
    ] {
        let actual: i64 = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
        assert_eq!(actual, 0, "{table} remains untouched");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_gate_rejects_disabled_and_unapproved_sources(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'PZK'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_pzk(&pool).await.expect_err("disabled source");
    assert!(error.to_string().contains("disabled"), "{error}");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending' WHERE key = 'PZK'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_pzk(&pool).await.expect_err("unapproved source");
    assert!(error.to_string().contains("not approved"), "{error}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sync_failure_records_error_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=520)).await;
    configure_source(&pool, &mock.base_url).await;
    run_pzk(&pool).await.unwrap().unwrap();
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION reject_pzk_sync() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'sync boom'; END $$;
         CREATE TRIGGER reject_pzk_sync_trigger BEFORE INSERT OR UPDATE ON amateur_nodes
             FOR EACH ROW EXECUTE FUNCTION reject_pzk_sync();",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_from_rows(
        (1..=520)
            .map(|id| {
                let mut row = row(id);
                row["updated_at"] = json!("2026-12-02 10:00:00");
                row
            })
            .collect(),
    ))
    .await;
    let error = run_pzk(&pool).await.expect_err("sync error fails the run");
    assert!(error.to_string().contains("boom"), "{error}");
    let after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, before, "sync failure does not prune rows");
    let (status, next): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PZK' AND request_key = 'pzk:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
}
