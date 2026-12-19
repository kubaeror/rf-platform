//! Mesh live source integration tests against local HTTP mocks and a migrated
//! PostGIS database. No test ever connects to meshmap.net or map.meshcore.io.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!   cargo test -p live-workers --test mesh_stream -- --ignored`

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde_json::{Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use live_workers::config::Config;
use live_workers::context::WorkerContext;
use live_workers::db::{self, MeshNodeDraft};
use live_workers::sources::mesh::{self, parse_meshtastic};

const MESHTASTIC_FIXTURE: &str = include_str!("fixtures/meshtastic_samples.json");

fn base_node() -> Value {
    let fixture: Value =
        serde_json::from_str(MESHTASTIC_FIXTURE).expect("Meshtastic fixture parses");
    fixture["samples"][0]["raw"].clone()
}

/// Build a valid Meshtastic snapshot with the minimum accepted node count.
fn large_meshtastic_body() -> String {
    let now = Utc::now().timestamp();
    let base = base_node();
    let mut root = Map::new();
    for index in 1..=1000_u32 {
        let mut node = base.clone();
        node["longName"] = Value::from(format!("Node {index}"));
        node["shortName"] = Value::from(format!("N{index:03}"));
        node["lastMapReport"] = Value::from(now - 60);
        node["seenBy"] = Value::from(
            std::iter::once(("msh/PL/2/map/".to_string(), Value::from(now - 60)))
                .collect::<Map<String, Value>>(),
        );
        node["latitude"] = Value::from(520_000_000 + i64::from(index) * 100);
        node["longitude"] = Value::from(210_000_000 + i64::from(index) * 100);
        root.insert(index.to_string(), node);
    }
    Value::Object(root).to_string()
}

/// Serve a fixed sequence of HTTP responses, one per accepted connection.
async fn serve(responses: Vec<String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock HTTP server");
    let address = listener.local_addr().expect("mock address");
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().await.expect("accept request");
            let mut buffer = vec![0_u8; 8192];
            let read = stream.read(&mut buffer).await.expect("read request");
            requests.push(String::from_utf8_lossy(&buffer[..read]).into_owned());
            stream
                .write_all(response.as_bytes())
                .await
                .expect("write response");
            stream.shutdown().await.expect("close response");
        }
        requests
    });

    (format!("http://{address}/nodes.json"), task)
}

fn http_response(status: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut response = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str(&format!("Content-Length: {}\r\n", body.len()));
    response.push_str("Connection: close\r\n\r\n");
    response.push_str(body);
    response
}

fn config(url: &str, meshtastic: bool, meshcore: bool) -> Config {
    Config::from_lookup(move |key| match key {
        "LIVE_MESHTASTIC_ENABLED" => Some(meshtastic.to_string()),
        "LIVE_MESHTASTIC_URL" => Some(url.to_string()),
        "LIVE_MESHCORE_ENABLED" => Some(meshcore.to_string()),
        "LIVE_MESHCORE_URL" => Some(url.to_string()),
        "LIVE_HTTP_TIMEOUT_SECS" => Some("10".to_string()),
        _ => None,
    })
    .expect("mesh test config")
}

async fn context(pool: sqlx::PgPool, config: Config) -> WorkerContext {
    WorkerContext::new(pool, Arc::new(config)).expect("worker context")
}

async fn allow_immediate_polls(pool: &sqlx::PgPool, source: &str) {
    sqlx::query("UPDATE source_catalog SET refresh_interval_secs = 0 WHERE key = $1")
        .bind(source)
        .execute(pool)
        .await
        .expect("allow immediate test polls");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshtastic_poll_writes_rows_and_honours_304(pool: sqlx::PgPool) {
    allow_immediate_polls(&pool, "MESHTASTIC").await;
    let body = large_meshtastic_body();
    let (url, server) = serve(vec![
        http_response(
            "200 OK",
            &[
                ("Content-Type", "application/json"),
                ("ETag", "\"mesh-v1\""),
            ],
            &body,
        ),
        http_response("304 Not Modified", &[("ETag", "\"mesh-v1\"")], ""),
    ])
    .await;

    let ctx = context(pool.clone(), config(&url, true, false)).await;
    let first = mesh::run_meshtastic(&ctx).await.expect("first poll");
    assert_eq!(first.seen, 1000);
    assert_eq!(first.changed, 1000);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM live_mesh_nodes")
        .fetch_one(&pool)
        .await
        .expect("node count");
    assert_eq!(count, 1000);

    let second = mesh::run_meshtastic(&ctx).await.expect("304 poll");
    assert_eq!(second.seen, 0);
    assert_eq!(second.changed, 0);

    let requests = server.await.expect("mock server");
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"mesh-v1\""),
        "second request must be conditional: {}",
        requests[1]
    );

    let (etag, last_count): (Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT etag, last_item_count FROM mesh_source_state WHERE source = 'MESHTASTIC'",
    )
    .fetch_one(&pool)
    .await
    .expect("mesh source state");
    assert_eq!(etag.as_deref(), Some("\"mesh-v1\""));
    assert_eq!(last_count, Some(1000));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshtastic_429_retries_then_fails_without_pruning(pool: sqlx::PgPool) {
    let (url, server) = serve(vec![
        http_response(
            "429 Too Many Requests",
            &[("Retry-After", "0"), ("Content-Type", "application/json")],
            "{\"error\":\"slow down\"}",
        ),
        http_response(
            "429 Too Many Requests",
            &[("Retry-After", "0"), ("Content-Type", "application/json")],
            "{\"error\":\"slow down\"}",
        ),
        http_response(
            "429 Too Many Requests",
            &[("Retry-After", "0"), ("Content-Type", "application/json")],
            "{\"error\":\"slow down\"}",
        ),
    ])
    .await;

    let ctx = context(pool.clone(), config(&url, true, false)).await;
    let error = mesh::run_meshtastic(&ctx)
        .await
        .expect_err("429 exhausts retries");
    assert!(
        error.to_string().contains("429") || error.to_string().contains("rate"),
        "unexpected error: {error:#}"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_mesh_nodes")
            .fetch_one(&pool)
            .await
            .expect("node count"),
        0
    );
    assert!(!server.await.expect("mock server").is_empty());

    // The failure is recorded for operators but leaves the last good snapshot
    // in place. A successful body is not required to exist for the first run.
    let error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM mesh_source_state WHERE source = 'MESHTASTIC'")
            .fetch_one(&pool)
            .await
            .expect("mesh source state");
    assert!(error.is_some(), "the poll failure must be recorded");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshcore_is_disabled_by_default_and_refuses_to_poll(pool: sqlx::PgPool) {
    let ctx = context(pool, config("http://127.0.0.1:9/nodes", true, false)).await;
    let error = mesh::run_meshcore(&ctx)
        .await
        .expect_err("MeshCore must stay disabled");
    assert!(
        error.to_string().contains("LIVE_MESHCORE_ENABLED"),
        "unexpected error: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn optout_filters_writes_and_purges_live_and_history(pool: sqlx::PgPool) {
    let parsed = parse_meshtastic(
        &Value::Object(Map::from_iter([("17521700".to_string(), base_node())])).to_string(),
        Utc::now(),
    )
    .expect("fixture");
    let draft = parsed.nodes.into_iter().next().expect("node");

    sqlx::query(
        "INSERT INTO mesh_node_optouts (source, node_id, reason)
         VALUES ('MESHTASTIC', '!010b5c24', 'owner request')",
    )
    .execute(&pool)
    .await
    .expect("opt-out");

    let stats = db::upsert_mesh_nodes(&pool, std::slice::from_ref(&draft))
        .await
        .expect("filtered upsert");
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_mesh_nodes")
            .fetch_one(&pool)
            .await
            .expect("live count"),
        0
    );

    // Even a row written before the opt-out is purged from both tables.
    db::delete_mesh_optout(&pool, "MESHTASTIC", "!010b5c24")
        .await
        .expect("temporarily clear");
    db::upsert_mesh_nodes(&pool, std::slice::from_ref(&draft))
        .await
        .expect("insert");
    sqlx::query(
        "INSERT INTO mesh_node_positions
             (source, node_id, observed_at, location, raw)
         VALUES ('MESHTASTIC', '!010b5c24', now(),
                 ST_SetSRID(ST_MakePoint(-106.4566784, 35.2059392), 4326)::geography,
                 '{}'::jsonb)",
    )
    .execute(&pool)
    .await
    .expect("history");
    let optout_id = db::add_mesh_optout(
        &pool,
        "MESHTASTIC",
        "!010b5c24",
        Some("owner request"),
        None,
        None,
    )
    .await
    .expect("opt-out added");

    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_mesh_nodes")
            .fetch_one(&pool)
            .await
            .expect("live count"),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mesh_node_positions")
            .fetch_one(&pool)
            .await
            .expect("history count"),
        0
    );
    let stats = db::upsert_mesh_nodes(&pool, std::slice::from_ref(&draft))
        .await
        .expect("still filtered");
    assert_eq!(stats.seen, 0);

    // Revocation is durable but stops filtering on the next poll.
    assert!(
        db::revoke_mesh_optout(&pool, optout_id, None)
            .await
            .expect("revoke")
    );
    let stats = db::upsert_mesh_nodes(&pool, &[draft])
        .await
        .expect("revoked opt-out no longer filters");
    assert_eq!(stats.seen, 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mesh_node_optouts
             WHERE id = $1 AND status = 'REVOKED' AND revoked_at IS NOT NULL"
        )
        .bind(optout_id)
        .fetch_one(&pool)
        .await
        .expect("revoked row"),
        1
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshcore_parser_and_writer_are_ready_but_gated(pool: sqlx::PgPool) {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/meshcore_samples.json"))
        .expect("MeshCore fixture");
    let nodes: Vec<Value> = fixture["samples"]
        .as_array()
        .expect("samples")
        .iter()
        .map(|sample| sample["raw"].clone())
        .collect();
    let parsed = mesh::parse_meshcore(&Value::Array(nodes).to_string(), Utc::now())
        .expect("MeshCore fixture parses");
    assert_eq!(parsed.nodes.len(), 4);

    let stats = db::upsert_mesh_nodes(&pool, &parsed.nodes)
        .await
        .expect("MeshCore rows write when explicitly invoked");
    assert_eq!(stats.seen, 4);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM live_mesh_nodes WHERE source = 'MESHCORE'"
        )
        .fetch_one(&pool)
        .await
        .expect("meshcore count"),
        4
    );

    // The deployed flag defaults to false; a run refuses before any request.
    let ctx = context(pool, config("http://127.0.0.1:9/nodes", true, false)).await;
    assert!(mesh::run_meshcore(&ctx).await.is_err());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_parse_failure_does_not_prune_the_last_good_snapshot(pool: sqlx::PgPool) {
    allow_immediate_polls(&pool, "MESHTASTIC").await;
    let body = large_meshtastic_body();
    let (url, server) = serve(vec![
        http_response("200 OK", &[("Content-Type", "application/json")], &body),
        http_response(
            "200 OK",
            &[("Content-Type", "application/json")],
            "{\"not\": \"enough nodes\"}",
        ),
    ])
    .await;

    let ctx = context(pool.clone(), config(&url, true, false)).await;
    mesh::run_meshtastic(&ctx).await.expect("first poll");
    let error = mesh::run_meshtastic(&ctx)
        .await
        .expect_err("collapsed snapshot is rejected");
    assert!(
        error.to_string().contains("at least 1000") || error.to_string().contains("no valid nodes"),
        "{error}"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_mesh_nodes")
            .fetch_one(&pool)
            .await
            .expect("node count"),
        1000
    );
    server.await.expect("mock server");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maintenance_prunes_stale_mesh_rows(pool: sqlx::PgPool) {
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, last_seen_at, raw, license, attribution, row_hash)
         VALUES
             ('MESHTASTIC', '!00000001', now() - interval '25 hours',
              '{}'::jsonb, 'test', 'test', repeat('a', 64)),
             ('MESHTASTIC', '!00000002', now(),
              '{}'::jsonb, 'test', 'test', repeat('b', 64)),
             ('MESHCORE', repeat('c', 64), now() - interval '91 days',
              '{}'::jsonb, 'test', 'test', repeat('c', 64)),
             ('MESHCORE', repeat('d', 64), now() - interval '29 days',
              '{}'::jsonb, 'test', 'test', repeat('d', 64))",
    )
    .execute(&pool)
    .await
    .expect("mesh rows");
    sqlx::query(
        "INSERT INTO mesh_node_positions (source, node_id, observed_at, location)
         VALUES ('MESHTASTIC', '!00000002', now() - interval '31 days',
                 ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography),
                ('MESHTASTIC', '!00000002', now(),
                 ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography)",
    )
    .execute(&pool)
    .await
    .expect("mesh history");

    live_workers::heartbeat::run_maintenance(&pool)
        .await
        .expect("maintenance");

    let sources: Vec<String> =
        sqlx::query_scalar("SELECT source || ':' || node_id FROM live_mesh_nodes ORDER BY node_id")
            .fetch_all(&pool)
            .await
            .expect("remaining rows");
    assert_eq!(
        sources,
        vec![
            "MESHTASTIC:!00000002".to_string(),
            format!("MESHCORE:{}", "d".repeat(64))
        ]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mesh_node_positions")
            .fetch_one(&pool)
            .await
            .expect("history count"),
        1
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mesh_node_draft_writes_no_history_for_a_second_identical_poll(pool: sqlx::PgPool) {
    let parsed = parse_meshtastic(
        &Value::Object(Map::from_iter([("17521700".to_string(), base_node())])).to_string(),
        Utc::now(),
    )
    .expect("fixture");
    let draft: MeshNodeDraft = parsed.nodes.into_iter().next().expect("node");

    db::upsert_mesh_nodes(&pool, std::slice::from_ref(&draft))
        .await
        .expect("first insert");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mesh_node_positions")
            .fetch_one(&pool)
            .await
            .expect("history count"),
        1
    );

    db::upsert_mesh_nodes(&pool, std::slice::from_ref(&draft))
        .await
        .expect("second insert");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mesh_node_positions")
            .fetch_one(&pool)
            .await
            .expect("history count"),
        1,
        "an identical observation must not append history"
    );

    tokio::time::sleep(Duration::from_millis(1)).await;
}
