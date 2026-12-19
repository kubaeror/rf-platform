//! End-to-end M17 worker tests against a local mock server and a PostGIS
//! database. The live GitHub host file is never contacted.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test m17_run -- --ignored`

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

fn metadata() -> Value {
    json!({
        "filename": "M17Hosts.json",
        "generated": "2026-12-05 07:38:31 UTC",
        "source_url": "https://github.com/M17-Project/hostfiles",
        "attribution": "Reflector data provided by DVRef — https://dvref.com/",
        "license": "https://creativecommons.org/licenses/by/4.0/",
        "modified": "test fixture",
    })
}

fn generated(id: usize) -> Value {
    json!({
        "designator": format!("M17-{id:03}"),
        "name": format!("Reflector {id}"),
        "slug": format!("m17-{id:03}"),
        "url": "https://example.test",
        "dns": format!("xlx{id}.example.org"),
        "ipv4": "192.0.2.10",
        "ipv6": null,
        "modules": ["A"],
        "encrypted": [],
        "port": 17000,
        "sponsor": "SP9TST",
        "country": "US",
        "ip_source": "dns",
        "dns_cache_updated_at": "2026-12-05T07:18:38.220649Z",
        "last_verified_at": "2026-11-21T10:13:51.457424Z",
        "network_type": "hosting",
        "source": "mrefd",
    })
}

fn host_file(reflectors: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "_metadata": metadata(),
        "reflectors": reflectors,
    }))
    .unwrap()
}

fn snapshot(count: usize) -> Vec<u8> {
    host_file((1..=count).map(generated).collect())
}

fn snapshot_with_polish_reflectors() -> Vec<u8> {
    let mut reflectors: Vec<Value> = (4..=120).map(generated).collect();
    reflectors.push(json!({
        "designator": "M17-512",
        "name": "M17-512 Warszawa Poland (26512)",
        "slug": "m17-512",
        "dns": null,
        "ipv4": "94.177.202.207",
        "ipv6": "2a00:6d40:72:101::1e1",
        "modules": ["A"],
        "port": 17000,
        "sponsor": "SQ5AC",
        "country": "PL",
        "network_type": "hosting",
        "source": "mrefd",
        "last_verified_at": "2026-11-21T10:13:51.457424Z",
    }));
    reflectors.push(json!({
        "designator": "M17-KAB",
        "name": "KAB Amateur Radio Club",
        "slug": "m17-kab",
        "dns": "xlx474.duckdns.org",
        "ipv4": "34.138.116.246",
        "ipv6": null,
        "modules": ["C", "D", "A", "B"],
        "port": 17000,
        "sponsor": "SP5PA",
        "country": "PL",
        "network_type": "hosting",
        "source": "mrefd",
        "last_verified_at": "2026-09-12T17:56:59.560216Z",
    }));
    reflectors.push(json!({
        "designator": "URFWAW",
        "name": "26512WarszawaNXDN",
        "slug": "urfwaw",
        "dns": null,
        "ipv4": "94.177.202.207",
        "ipv6": null,
        "modules": [{"module": "A", "slug": "waw-module-a"}, {"module": "M"}],
        "port": 17000,
        "sponsor": "SQ5AC",
        "country": "PL",
        "network_type": "hosting",
        "source": "urfd",
        "last_verified_at": null,
    }));
    host_file(reflectors)
}

fn host_file_with_license(license: &str) -> Vec<u8> {
    let mut payload: Value = serde_json::from_slice(&snapshot(120)).unwrap();
    payload["_metadata"]["license"] = json!(license);
    serde_json::to_vec(&payload).unwrap()
}

fn host_file_with_name(designator: &str, name: &str) -> Vec<u8> {
    let mut payload: Value = serde_json::from_slice(&snapshot_with_polish_reflectors()).unwrap();
    for reflector in payload["reflectors"].as_array_mut().unwrap() {
        if reflector["designator"] == designator {
            reflector["name"] = json!(name);
        }
    }
    serde_json::to_vec(&payload).unwrap()
}

async fn configure_source(pool: &PgPool, base_url: &str) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'M17'",
    )
    .bind(format!("{base_url}/M17Hosts.json"))
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(
        updated, 1,
        "the M17 source row must exist; a renamed key must not fall back to the live endpoint"
    );
}

async fn run_m17(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::M17).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn m17_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, String, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, category, license, attribution
         FROM source_catalog WHERE key = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .expect("M17 source row");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 3600);
    assert_eq!(source.4, 2, "daily fetch budget");
    assert_eq!(source.5, "AMATEUR");
    assert_eq!(source.6, "CC BY 4.0");
    assert_eq!(
        source.7,
        "M17 Project hostfiles (CC BY 4.0); data provided by DVRef"
    );

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'm17-reflectors'",
    )
    .fetch_one(&pool)
    .await
    .expect("m17-reflectors worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "86400s");
    assert_eq!(
        worker.3,
        "https://raw.githubusercontent.com/M17-Project/hostfiles/main/M17Hosts.json"
    );
    assert!(worker.4);
    assert!(!worker.5, "M17 needs no secrets");

    let network: (String, String, String, bool) = sqlx::query_as(
        "SELECT source_key, attribution, mode, enabled FROM amateur_networks
         WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .expect("M17 network row");
    assert_eq!(network.0, "M17");
    assert_eq!(
        network.1,
        "M17 Project hostfiles (CC BY 4.0); data provided by DVRef"
    );
    assert_eq!(network.2, "M17");
    assert!(network.3);
}

type ReflectorRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Vec<String>,
    Option<String>,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
    String,
    String,
    String,
    Value,
);

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_reflectors_and_network_provenance(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_m17(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 120);
    assert_eq!(stats.changed, 120);
    assert!(!stats.skipped);

    let reflector: ReflectorRow = sqlx::query_as(
        "SELECT network_id, external_id, designator, name, modules, host, port,
                country_code, sponsor, last_verified_at, source_key, license,
                attribution, raw
         FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'M17-512'",
    )
    .fetch_one(&pool)
    .await
    .expect("M17-512 reflector");
    assert_eq!(reflector.0, "M17");
    assert_eq!(reflector.1, "M17-512");
    assert_eq!(reflector.2.as_deref(), Some("M17-512"));
    assert_eq!(
        reflector.3.as_deref(),
        Some("M17-512 Warszawa Poland (26512)")
    );
    assert_eq!(reflector.4, ["A"]);
    assert_eq!(
        reflector.5.as_deref(),
        None,
        "an ipv4-only reflector stores no host; raw IPs are never persisted"
    );
    assert_eq!(reflector.6, Some(17000));
    assert_eq!(reflector.7.as_deref(), Some("PL"));
    assert_eq!(reflector.8.as_deref(), Some("SQ5AC"));
    assert!(reflector.9.is_some());
    assert_eq!(reflector.10, "M17");
    assert_eq!(reflector.11, "CC BY 4.0");
    assert_eq!(
        reflector.12,
        "M17 Project hostfiles (CC BY 4.0); data provided by DVRef"
    );
    assert_eq!(reflector.13["designator"], "M17-512");
    let raw = reflector.13.as_object().unwrap();
    for key in ["lat", "lon", "latitude", "longitude", "coordinates"] {
        assert!(!raw.contains_key(key), "no coordinate field in {key}");
    }

    let kab: (Option<String>, Vec<String>) = sqlx::query_as(
        "SELECT host, modules FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'M17-KAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kab.0.as_deref(), Some("xlx474.duckdns.org"));
    assert_eq!(kab.1, ["C", "D", "A", "B"]);

    let urf: (Option<String>, Vec<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT host, modules, last_verified_at FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'URFWAW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(urf.0.as_deref(), None, "raw IPv4 hosts are not stored");
    assert_eq!(urf.1, ["A", "M"], "module objects are normalised");
    assert_eq!(urf.2, None);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 120);

    let network: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Value) = sqlx::query_as(
        "SELECT last_seen, fetched_at, metadata FROM amateur_networks
         WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(network.0.is_some());
    assert!(network.1.is_some());
    assert_eq!(network.2["generated"], "2026-12-05 07:38:31 UTC");
    assert_eq!(network.2["reflectors"], 120);
    assert_eq!(network.2["poland_rows"], 3);
    assert_eq!(network.2["source_rows"], 120);
    assert_eq!(network.2["skipped_rows"], 0);

    let heartbeat: (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'm17-reflectors'),
                (SELECT status FROM worker_runs WHERE worker = 'm17-reflectors'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), "OK".to_string()));

    let freshness: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.0.is_some());
    assert!(freshness.1.is_none());

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /M17Hosts.json "));
    assert!(
        requests[0].contains("user-agent: rf-platform-m17/0.1"),
        "the M17 UA is exact: {}",
        requests[0]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent_and_refresh_names_and_timestamps(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;

    run_m17(&pool).await.unwrap().unwrap();
    let first: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17')
         FROM amateur_networks WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    mock.set_body(host_file_with_name("M17-512", "Renamed reflector"))
        .await;
    let second = run_m17(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 120);
    assert_eq!(second.changed, 120);

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17')
         FROM amateur_networks WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.2, 120, "the unique upsert must not duplicate rows");
    assert!(after.0 > first.0, "last_seen advances");
    assert!(after.1 > first.1, "fetched_at advances");

    let name: String = sqlx::query_scalar(
        "SELECT name FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'M17-512'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Renamed reflector");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn opted_out_reflectors_are_deleted_and_never_reinserted(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool).await.unwrap().unwrap();

    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('M17', 'M17-512', 'test removal request')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(host_file_with_name("M17-512", "Changed for opt-out"))
        .await;

    let stats = run_m17(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 120);
    assert_eq!(stats.changed, 119, "the opted-out reflector is not written");

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 119);
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'M17-512'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0, "an existing opted-out reflector is removed");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'URFWAW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1, "the other reflectors remain");
    let optout: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_optouts
         WHERE network_id = 'M17' AND external_id = 'M17-512'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(optout, 1, "the opt-out record itself is retained");

    mock.set_body(host_file_with_name("M17-512", "Changed again"))
        .await;
    let again = run_m17(&pool).await.unwrap().unwrap();
    assert_eq!(again.seen, 120);
    assert_eq!(again.changed, 119, "a later run does not re-add it");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn short_snapshot_aborts_and_preserves_the_existing_catalog(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool).await.unwrap().unwrap();
    let before: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness WHERE source_key = 'M17'),
                fetched_at FROM amateur_networks WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    mock.set_body(snapshot(99)).await;
    let error = run_m17(&pool)
        .await
        .expect_err("99 reflectors are not a complete M17 snapshot");
    assert!(
        error
            .to_string()
            .contains("below the 100-reflector minimum"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 120, "a short snapshot must not prune existing rows");

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness WHERE source_key = 'M17'),
                fetched_at FROM amateur_networks WHERE network_id = 'M17'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.0, before.0, "last_success_at does not advance");
    assert_eq!(after.1, before.1, "the network row is not touched");

    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("below the 100-reflector minimum")),
        "the failure is recorded: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_half_of_current_aborts_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(234)).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool).await.unwrap().unwrap();

    mock.set_body(snapshot(110)).await;
    let error = run_m17(&pool)
        .await
        .expect_err("110 is above the 100-reflector floor but below half of 234");
    assert!(
        error.to_string().contains("below half of the current 234"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 234, "an incomplete snapshot must not prune");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id = 'M17-234'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn complete_snapshot_prunes_reflectors_missing_from_the_host_file(pool: PgPool) {
    let mock = MockServer::start(snapshot(234)).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool).await.unwrap().unwrap();

    // Exactly half of the current catalog is still a complete snapshot.
    mock.set_body(snapshot(117)).await;
    let stats = run_m17(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 117);
    assert_eq!(stats.changed, 117);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        count, 117,
        "rows absent from a complete snapshot are pruned"
    );
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_reflectors
         WHERE network_id = 'M17' AND external_id IN ('M17-118', 'M17-234')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wrong_licence_aborts_without_writing(pool: PgPool) {
    let mock = MockServer::start(host_file_with_license("All rights reserved")).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_m17(&pool)
        .await
        .expect_err("a non-CC host file must be rejected");
    assert!(
        error.to_string().contains("CC BY 4.0"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    let network: (Option<DateTime<Utc>>, Value) =
        sqlx::query_as("SELECT last_seen, metadata FROM amateur_networks WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(network.0, None, "the network row is not touched");
    assert_eq!(network.1, json!({}));
    let last_success: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(last_success, None);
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

    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool)
        .await
        .expect("the M17 worker must not touch UKE or C11 tables")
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
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'M17'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_m17(&pool).await.expect_err("disabled source");
    assert!(error.to_string().contains("disabled"), "{error}");

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending'
         WHERE key = 'M17'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_m17(&pool).await.expect_err("unapproved source");
    assert!(error.to_string().contains("not approved"), "{error}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sync_failure_records_error_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_polish_reflectors()).await;
    configure_source(&pool, &mock.base_url).await;
    run_m17(&pool).await.unwrap().unwrap();
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION reject_m17_sync() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'sync boom'; END $$;
         CREATE TRIGGER reject_m17_sync_trigger BEFORE INSERT OR UPDATE ON amateur_reflectors
             FOR EACH ROW EXECUTE FUNCTION reject_m17_sync();",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(host_file_with_name("M17-512", "Changed"))
        .await;
    let error = run_m17(&pool).await.expect_err("sync error fails the run");
    assert!(error.to_string().contains("boom"), "{error}");
    let after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, before, "sync failure does not prune rows");
    let (status, next): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'M17' AND request_key = 'm17:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
}
