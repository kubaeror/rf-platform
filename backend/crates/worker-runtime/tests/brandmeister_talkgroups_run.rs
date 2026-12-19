//! End-to-end BrandMeister talkgroup worker tests against a local mock server
//! and a PostGIS database. The live BrandMeister API is never contacted.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test brandmeister_talkgroups_run -- --ignored`

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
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

fn default_name(tgid: i32) -> String {
    match tgid {
        260 => "Poland".to_string(),
        2_600 => "Polonia TG".to_string(),
        other => format!("Talkgroup {other}"),
    }
}

fn snapshot_with(ids: impl IntoIterator<Item = i32>, overrides: &[(i32, &str)]) -> Vec<u8> {
    let mut map = Map::new();
    for tgid in ids {
        let name = overrides
            .iter()
            .find(|(override_id, _)| *override_id == tgid)
            .map(|(_, name)| (*name).to_string())
            .unwrap_or_else(|| default_name(tgid));
        map.insert(tgid.to_string(), Value::String(name));
    }
    serde_json::to_vec(&Value::Object(map)).unwrap()
}

fn snapshot(ids: impl IntoIterator<Item = i32>) -> Vec<u8> {
    snapshot_with(ids, &[])
}

fn snapshot_with_entries(ids: impl IntoIterator<Item = i32>, extra: &[(&str, Value)]) -> Vec<u8> {
    let Value::Object(mut map) = serde_json::from_slice(&snapshot(ids)).unwrap() else {
        unreachable!("snapshot is an object map");
    };
    for (key, value) in extra {
        map.insert((*key).to_string(), value.clone());
    }
    serde_json::to_vec(&Value::Object(map)).unwrap()
}

async fn configure_source(pool: &PgPool, base_url: &str) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'BRANDMEISTER_TALKGROUPS'",
    )
    .bind(format!("{base_url}/v2/talkgroup"))
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(
        updated, 1,
        "the BRANDMEISTER_TALKGROUPS source row must exist; a renamed key must not fall back to the live endpoint"
    );
}

async fn run_brandmeister(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::BrandmeisterTalkgroups).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn brandmeister_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (
        bool,
        String,
        String,
        i32,
        i32,
        String,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                    daily_budget, category, attribution, license
             FROM source_catalog WHERE key = 'BRANDMEISTER_TALKGROUPS'",
    )
    .fetch_one(&pool)
    .await
    .expect("BRANDMEISTER_TALKGROUPS source row");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 3600);
    assert_eq!(source.4, 2, "daily fetch budget");
    assert_eq!(source.5, "AMATEUR");
    assert_eq!(source.6, "Dane: BrandMeister");
    assert_eq!(source.7, None, "no explicit BrandMeister data licence");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'brandmeister-talkgroups'",
    )
    .fetch_one(&pool)
    .await
    .expect("brandmeister-talkgroups worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "604800s");
    assert_eq!(worker.3, "https://api.brandmeister.network/v2/talkgroup");
    assert!(worker.4);
    assert!(!worker.5, "BrandMeister needs no secrets");

    let network: (String, String, bool, String) = sqlx::query_as(
        "SELECT source_key, attribution, enabled, mode FROM amateur_networks
         WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .expect("BRANDMEISTER network row");
    assert_eq!(network.0, "BRANDMEISTER_TALKGROUPS");
    assert_eq!(network.1, "Dane: BrandMeister");
    assert!(network.2);
    assert_eq!(network.3, "DMR");
}

type TalkgroupRow = (
    String,
    i32,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i16>,
    Option<String>,
    String,
    Value,
    Option<DateTime<Utc>>,
);

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_talkgroups_and_network_provenance(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=2_600)).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 2_600);
    assert_eq!(stats.changed, 2_600);
    assert!(!stats.skipped);

    let poland: TalkgroupRow = sqlx::query_as(
        "SELECT network_id, tgid, name, external_id, country_code, description,
                language, timeslot, bridge, source_key, raw, fetched_at
         FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 260",
    )
    .fetch_one(&pool)
    .await
    .expect("talkgroup 260");
    assert_eq!(poland.0, "BRANDMEISTER");
    assert_eq!(poland.1, 260);
    assert_eq!(poland.2, "Poland");
    assert_eq!(poland.3, "260");
    assert_eq!(poland.4, None, "country_code is null");
    assert_eq!(poland.5, None, "no description is invented");
    assert_eq!(poland.6, None);
    assert_eq!(poland.7, None);
    assert_eq!(poland.8, None);
    assert_eq!(poland.9, "BRANDMEISTER_TALKGROUPS");
    assert_eq!(poland.10, json!({"name": "Poland"}));
    assert!(poland.11.is_some());

    let polonia: (String, String) = sqlx::query_as(
        "SELECT name, external_id FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 2600",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(polonia, ("Polonia TG".to_string(), "2600".to_string()));

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 2_600);

    let network: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Value) = sqlx::query_as(
        "SELECT last_seen, fetched_at, metadata FROM amateur_networks
         WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(network.0.is_some());
    assert!(network.1.is_some());
    assert_eq!(network.2["talkgroups"], 2_600);
    assert_eq!(network.2["source_rows"], 2_600);
    assert_eq!(network.2["skipped_rows"], 0);

    let heartbeat: (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'brandmeister-talkgroups'),
                (SELECT status FROM worker_runs WHERE worker = 'brandmeister-talkgroups'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), "OK".to_string()));

    let freshness: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.0.is_some());
    assert!(freshness.1.is_none());

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /v2/talkgroup "));
    assert!(
        requests[0].contains("user-agent: rf-platform-brandmeister-talkgroups/0.1"),
        "the BrandMeister UA is exact: {}",
        requests[0]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent_and_refresh_names_and_timestamps(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=2_600)).await;
    configure_source(&pool, &mock.base_url).await;

    run_brandmeister(&pool).await.unwrap().unwrap();
    let first: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER')
         FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    mock.set_body(snapshot_with(1..=2_600, &[(260, "Poland renamed")]))
        .await;
    let second = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 2_600);
    assert_eq!(second.changed, 2_600);

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT last_seen, fetched_at,
                (SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER')
         FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.2, 2_600, "the unique upsert must not duplicate rows");
    assert!(after.0 > first.0, "last_seen advances");
    assert!(after.1 > first.1, "fetched_at advances");

    let name: String = sqlx::query_scalar(
        "SELECT name FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 260",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Poland renamed");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn opted_out_talkgroups_are_deleted_and_never_reinserted(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=1_200)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool).await.unwrap().unwrap();

    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('BRANDMEISTER', '260', 'test removal request')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_with(1..=1_200, &[(260, "Changed for opt-out")]))
        .await;

    let stats = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1_200);
    assert_eq!(stats.changed, 1_199, "the opted-out row is not written");

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1_199);
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 260",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0, "an existing opted-out talkgroup is removed");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 1200",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1, "the other talkgroups remain");

    let optout: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_optouts
         WHERE network_id = 'BRANDMEISTER' AND external_id = '260'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(optout, 1, "the opt-out record itself is retained");

    mock.set_body(snapshot_with(1..=1_200, &[(260, "Changed again")]))
        .await;
    let again = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(again.seen, 1_200);
    assert_eq!(again.changed, 1_199, "a later run does not re-add it");

    let absent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 260",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(absent, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn blank_and_invalid_entries_are_skipped_before_the_upsert(pool: PgPool) {
    let mock = MockServer::start(snapshot_with_entries(
        1..=1_100,
        &[
            ("9001", json!("   ")),
            ("9002", json!(42)),
            ("not-a-tgid", json!("Invalid key")),
        ],
    ))
    .await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1_100);
    assert_eq!(stats.changed, 1_100);

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1_100);
    let invalid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER'
           AND (tgid >= 9000 OR external_id = 'not-a-tgid')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(invalid, 0);

    let metadata: Value = sqlx::query_scalar(
        "SELECT metadata FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(metadata["talkgroups"], 1_100);
    assert_eq!(metadata["source_rows"], 1_103);
    assert_eq!(metadata["skipped_rows"], 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn short_snapshot_aborts_and_preserves_existing_catalog(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=1_200)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool).await.unwrap().unwrap();
    let before: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'BRANDMEISTER_TALKGROUPS'),
                fetched_at FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    mock.set_body(snapshot(1..=999)).await;
    let error = run_brandmeister(&pool)
        .await
        .expect_err("a 999-key map is not a complete BrandMeister snapshot");
    assert!(
        error.to_string().contains("below the 1000-row minimum"),
        "unexpected error: {error}"
    );

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        count, 1_200,
        "a short snapshot must not prune existing rows"
    );

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'BRANDMEISTER_TALKGROUPS'),
                fetched_at FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.0, before.0, "last_success_at does not advance");
    assert_eq!(after.1, before.1, "the network row is not touched");

    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("below the 1000-row minimum")),
        "the failure is recorded: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_half_of_current_aborts_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=2_600)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool).await.unwrap().unwrap();
    let before: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'BRANDMEISTER_TALKGROUPS'),
                fetched_at FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    mock.set_body(snapshot(1..=1_200)).await;
    let error = run_brandmeister(&pool)
        .await
        .expect_err("1,200 is above the floor but below half of 2,600");
    assert!(
        error.to_string().contains("below half of the current 2600"),
        "unexpected error: {error}"
    );

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 2_600, "an incomplete snapshot must not prune");
    let retained: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid = 2600",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1);

    let after: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT last_success_at FROM source_freshness
                 WHERE source_key = 'BRANDMEISTER_TALKGROUPS'),
                fetched_at FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn complete_snapshot_prunes_talkgroups_missing_from_the_map(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=2_600)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool).await.unwrap().unwrap();

    // Exactly half of the current catalog is still a complete snapshot.
    mock.set_body(snapshot(1..=1_300)).await;
    let stats = run_brandmeister(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1_300);
    assert_eq!(stats.changed, 1_300);

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        count, 1_300,
        "rows absent from a complete snapshot are pruned"
    );
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups
         WHERE network_id = 'BRANDMEISTER' AND tgid IN (1301, 2600)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0);

    let metadata: Value = sqlx::query_scalar(
        "SELECT metadata FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(metadata["talkgroups"], 1_300);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn malformed_response_aborts_without_writing(pool: PgPool) {
    let mock = MockServer::start(br#"["260", "Poland"]"#.to_vec()).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_brandmeister(&pool)
        .await
        .expect_err("an array is not the BrandMeister object map");
    assert!(
        error.to_string().contains("not a JSON object map"),
        "unexpected error: {error}"
    );

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    let last_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'",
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

    let mock = MockServer::start(snapshot(1..=1_200)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool)
        .await
        .expect("the BrandMeister worker must not touch UKE or C11 tables")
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
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BRANDMEISTER_TALKGROUPS'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_brandmeister(&pool).await.expect_err("disabled source");
    assert!(error.to_string().contains("disabled"), "{error}");

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending'
         WHERE key = 'BRANDMEISTER_TALKGROUPS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_brandmeister(&pool)
        .await
        .expect_err("unapproved source");
    assert!(error.to_string().contains("not approved"), "{error}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sync_failure_records_error_without_pruning(pool: PgPool) {
    let mock = MockServer::start(snapshot(1..=1_200)).await;
    configure_source(&pool, &mock.base_url).await;
    run_brandmeister(&pool).await.unwrap().unwrap();
    let before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION reject_bm_sync() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'sync boom'; END $$;
         CREATE TRIGGER reject_bm_sync_trigger BEFORE INSERT OR UPDATE ON amateur_talkgroups
             FOR EACH ROW EXECUTE FUNCTION reject_bm_sync();",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_body(snapshot_with(1..=1_200, &[(260, "Changed")]))
        .await;
    let error = run_brandmeister(&pool)
        .await
        .expect_err("sync error fails the run");
    assert!(error.to_string().contains("boom"), "{error}");
    let after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "sync failure does not prune rows");
    let (status, next): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'
           AND request_key = 'brandmeister_talkgroups:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
}
