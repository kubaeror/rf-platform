//! End-to-end AllStar worker tests against a local mock server and a PostGIS
//! database. The live AllStarLink AllMon endpoint is never contacted.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test allstar_run -- --ignored`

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
                        "HTTP/1.1 {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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

fn pl_line(id: u32) -> String {
    if id == 1 {
        format!("{id}|SP9T{id:03}|Node {id}|Site {id} | Main")
    } else {
        format!("{id}|SP9T{id:03}|Node {id}|Site {id}")
    }
}

fn snapshot(ids: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut lines: Vec<String> = ids.into_iter().map(pl_line).collect();
    lines.push("9001|DL1ABC|German node|Berlin".to_string());
    lines.push("9002|OK1ABC|Czech node|Prague".to_string());
    lines.push("9003|F1ABC|French node|Paris".to_string());
    lines.push("9004|OE1ABC|Austrian node|Vienna".to_string());
    lines.push("9005|SPARE|Spare placeholder|Falls City".to_string());
    lines.push("not-a-node|SP9BAD|Broken node|Nowhere".to_string());
    lines.push("9006|SP9TOO|too".to_string());
    lines.push(String::new());
    lines.push(";Generated at 2026-12-05 11:58:54 UTC by aws-east1a-portal0".to_string());
    lines.join("\n").into_bytes()
}

fn snapshot_with_description(
    ids: impl IntoIterator<Item = u32>,
    id: u32,
    description: &str,
) -> Vec<u8> {
    let mut lines: Vec<String> = ids
        .into_iter()
        .map(|current| {
            if current == id {
                format!("{current}|SP9T{current:03}|{description}|Site {current}")
            } else {
                pl_line(current)
            }
        })
        .collect();
    lines.push("9001|DL1ABC|German node|Berlin".to_string());
    lines.push("9002|CK1ABC|Czech node|Prague".to_string());
    lines.join("\n").into_bytes()
}

async fn configure_source(pool: &PgPool, base_url: &str) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'ALLSTAR'",
    )
    .bind(format!("{base_url}/allmondb.php"))
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(
        updated, 1,
        "the ALLSTAR source row must exist; a renamed key must not fall back to the live endpoint"
    );
}

async fn run_allstar(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::Allstar).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn allstar_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, String, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, category, license, attribution
         FROM source_catalog WHERE key = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .expect("ALLSTAR source row");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 3600);
    assert_eq!(source.4, 4, "daily fetch budget");
    assert_eq!(source.5, "AMATEUR");
    assert_eq!(source.6, "CC BY-SA 4.0");
    assert_eq!(source.7, "Dane: AllStarLink (CC BY-SA 4.0)");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'allstar-nodes'",
    )
    .fetch_one(&pool)
    .await
    .expect("allstar-nodes worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_CSV");
    assert_eq!(worker.2, "21600s");
    assert_eq!(worker.3, "https://allmondb.allstarlink.org/allmondb.php");
    assert!(worker.4);
    assert!(!worker.5, "AllStar needs no secrets");

    let network: (String, String, String, bool) = sqlx::query_as(
        "SELECT source_key, attribution, mode, enabled FROM amateur_networks
         WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .expect("ALLSTAR network row");
    assert_eq!(network.0, "ALLSTAR");
    assert_eq!(network.1, "Dane: AllStarLink (CC BY-SA 4.0)");
    assert_eq!(network.2, "AllStar");
    assert!(network.3);
}

type NodeRow = (
    String,
    String,
    Option<String>,
    Vec<String>,
    Option<i64>,
    Option<i64>,
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    Option<DateTime<Utc>>,
    Value,
);

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_polish_nodes_and_network_provenance(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_allstar(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 40);
    assert_eq!(stats.changed, 40);
    assert!(!stats.skipped);

    let node: NodeRow = sqlx::query_as(
        "SELECT external_id, callsign, name, modes, freq_hz,
                offset_hz, (location IS NULL), location_text, country_code,
                status, source_key, license, attribution, confidence,
                last_seen_at, raw
         FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .expect("first AllStar node");
    assert_eq!(node.0, "1");
    assert_eq!(node.1, "SP9T001");
    assert_eq!(node.2.as_deref(), Some("Node 1"));
    assert_eq!(node.3, ["AllStar"]);
    assert_eq!(node.4, None, "no frequency is invented");
    assert_eq!(node.5, None, "no offset is invented");
    assert!(node.6, "AllStar nodes are not geocoded");
    assert_eq!(
        node.7.as_deref(),
        Some("Site 1 | Main"),
        "extra pipes stay in the location"
    );
    assert_eq!(node.8.as_deref(), Some("PL"));
    assert_eq!(node.9, None, "no status is invented");
    assert_eq!(node.10, "ALLSTAR");
    assert_eq!(node.11, "CC BY-SA 4.0");
    assert_eq!(node.12, "Dane: AllStarLink (CC BY-SA 4.0)");
    assert_eq!(node.13, "UNKNOWN");
    assert_eq!(node.14, None, "AllMon has no last-seen timestamp");
    assert_eq!(
        node.15,
        json!({
            "node": "1",
            "callsign": "SP9T001",
            "description": "Node 1",
            "location": "Site 1 | Main",
        })
    );
    let raw = node.15.as_object().unwrap();
    for key in ["latitude", "longitude", "lat", "lon", "ip", "ipv4"] {
        assert!(!raw.contains_key(key), "no IP or coordinate field in {key}");
    }

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 40);

    let network: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Value) = sqlx::query_as(
        "SELECT last_seen, fetched_at, metadata FROM amateur_networks
         WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(network.0.is_some());
    assert!(network.1.is_some());
    assert_eq!(network.2["nodes"], 40);
    assert_eq!(network.2["poland_nodes"], 40);
    assert_eq!(network.2["source_rows"], 47);
    assert_eq!(network.2["skipped_rows"], 7);

    let heartbeat: (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'allstar-nodes'),
                (SELECT status FROM worker_runs WHERE worker = 'allstar-nodes'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), "OK".to_string()));

    let freshness: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.0.is_some());
    assert!(freshness.1.is_none());

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1, "only AllMon is ever fetched");
    assert!(requests[0].starts_with("GET /allmondb.php "));
    assert!(
        requests[0].contains("user-agent: rf-platform-allstar/0.1"),
        "the AllStar UA is exact: {}",
        requests[0]
    );
    assert!(!requests[0].contains("gennodes.php"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent_and_refresh_names_and_timestamps(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;

    run_allstar(&pool).await.unwrap().unwrap();
    let first: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR')
         FROM amateur_networks WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    mock.set_body(snapshot_with_description(1..=40, 1, "Renamed node"))
        .await;
    let second = run_allstar(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 40);
    assert_eq!(second.changed, 40);

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR')
         FROM amateur_networks WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.2, 40, "the unique upsert must not duplicate rows");
    assert!(after.0 > first.0, "last_seen advances");
    assert!(after.1 > first.1, "fetched_at advances");

    let name: String = sqlx::query_scalar(
        "SELECT name FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Renamed node");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn opted_out_nodes_are_deleted_and_never_reinserted(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool).await.unwrap().unwrap();

    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('ALLSTAR', '1', 'test removal request')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_with_description(1..=40, 1, "Changed for opt-out"))
        .await;

    let stats = run_allstar(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 40);
    assert_eq!(stats.changed, 39, "the opted-out node is not written");

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 39);
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0, "an existing opted-out node is removed");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id = '40'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1, "the other nodes remain");
    let optout: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_optouts
         WHERE network_id = 'ALLSTAR' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(optout, 1, "the opt-out record itself is retained");

    mock.set_body(snapshot_with_description(1..=40, 1, "Changed again"))
        .await;
    let again = run_allstar(&pool).await.unwrap().unwrap();
    assert_eq!(again.seen, 40);
    assert_eq!(again.changed, 39, "a later run does not re-add it");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn short_snapshot_aborts_and_preserves_the_existing_catalog(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool).await.unwrap().unwrap();
    let before: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'ALLSTAR'),
                fetched_at FROM amateur_networks WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    mock.set_body(snapshot(1..=29)).await;
    let error = run_allstar(&pool)
        .await
        .expect_err("29 Polish nodes are not a complete AllStar snapshot");
    assert!(
        error.to_string().contains("below the 30-node minimum"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 40, "a short snapshot must not prune existing rows");

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'ALLSTAR'),
                fetched_at FROM amateur_networks WHERE network_id = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.0, before.0, "last_success_at does not advance");
    assert_eq!(after.1, before.1, "the network row is not touched");

    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("below the 30-node minimum")),
        "the failure is recorded: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_half_of_current_aborts_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=70)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool).await.unwrap().unwrap();

    mock.set_body(snapshot(1..=34)).await;
    let error = run_allstar(&pool)
        .await
        .expect_err("34 is above the 30-node floor but below half of 70");
    assert!(
        error.to_string().contains("below half of the current 70"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 70, "an incomplete snapshot must not prune");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id = '70'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn complete_snapshot_prunes_nodes_missing_from_the_listing(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool).await.unwrap().unwrap();

    // Exactly half of the current catalog is still a complete snapshot.
    mock.set_body(snapshot(1..=30)).await;
    let stats = run_allstar(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 30);
    assert_eq!(stats.changed, 30);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 30, "rows absent from a complete snapshot are pruned");
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_nodes
         WHERE network_id = 'ALLSTAR' AND external_id IN ('31', '40')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn malformed_listing_aborts_without_writing(pool: PgPool) {
    let mock = MockServer::start(b"<html><body>bad gateway</body></html>".to_vec()).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_allstar(&pool)
        .await
        .expect_err("an HTML error page is not an AllMon listing");
    assert!(
        error.to_string().contains("below the 30-node minimum"),
        "unexpected error: {error}"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    let last_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'ALLSTAR'",
    )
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

    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool)
        .await
        .expect("the AllStar worker must not touch UKE or C11 tables")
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
async fn gennodes_override_is_rejected_before_fetch(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'ALLSTAR'",
    )
    .bind(format!("{}/gennodes.php?format=raw", mock.base_url))
    .execute(&pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1);

    let error = run_allstar(&pool)
        .await
        .expect_err("gennodes.php must never be fetched");
    assert!(
        error.to_string().contains("gennodes.php"),
        "unexpected error: {error}"
    );
    assert!(
        mock.requests().await.is_empty(),
        "the gennodes guard runs before any HTTP request"
    );

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    let network_last_seen: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(network_last_seen, None);
    let last_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'ALLSTAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_success, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_gate_rejects_disabled_and_unapproved_sources(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'ALLSTAR'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_allstar(&pool).await.expect_err("disabled source");
    assert!(error.to_string().contains("disabled"), "{error}");

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending'
         WHERE key = 'ALLSTAR'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_allstar(&pool).await.expect_err("unapproved source");
    assert!(error.to_string().contains("not approved"), "{error}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sync_failure_records_error_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=40)).await;
    configure_source(&pool, &mock.base_url).await;
    run_allstar(&pool).await.unwrap().unwrap();
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION reject_allstar_sync() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'sync boom'; END $$;
         CREATE TRIGGER reject_allstar_sync_trigger BEFORE INSERT OR UPDATE ON amateur_nodes
             FOR EACH ROW EXECUTE FUNCTION reject_allstar_sync();",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_with_description(1..=40, 1, "Changed"))
        .await;
    let error = run_allstar(&pool)
        .await
        .expect_err("sync error fails the run");
    assert!(error.to_string().contains("boom"), "{error}");
    let after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, before, "sync failure does not prune rows");
    let (status, next): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'ALLSTAR' AND request_key = 'allstar:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
}
