//! PeeringDB daily snapshot worker tests (ignored DB/mock integration).
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!  cargo test -p worker-runtime --test peeringdb -- --ignored --test-threads=1`

#![allow(clippy::type_complexity)]

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::http_cache;
use worker_runtime::sources::peeringdb::{self, SnapshotBatch, SnapshotParts};
use worker_runtime::{WorkerSource, run_once};

const FORBIDDEN: [&str; 7] = [
    "secret@example.test",
    "+48000",
    "21715 Filigree Ct",
    "192.0.2.10",
    "2001:db8::10",
    "raw-secret",
    "private notes",
];

fn fixture(object: &str) -> Vec<u8> {
    match object {
        "fac" => include_bytes!("fixtures/peeringdb/fac-0.json").to_vec(),
        "ix" => include_bytes!("fixtures/peeringdb/ix-0.json").to_vec(),
        "org" => include_bytes!("fixtures/peeringdb/org-0.json").to_vec(),
        "net" => include_bytes!("fixtures/peeringdb/net-0.json").to_vec(),
        "carrier" => include_bytes!("fixtures/peeringdb/carrier-0.json").to_vec(),
        "netfac" => include_bytes!("fixtures/peeringdb/netfac-0.json").to_vec(),
        "netixlan" => include_bytes!("fixtures/peeringdb/netixlan-0.json").to_vec(),
        "carrierfac" => include_bytes!("fixtures/peeringdb/carrierfac-0.json").to_vec(),
        "ixfac" => include_bytes!("fixtures/peeringdb/ixfac-0.json").to_vec(),
        other => panic!("unknown object {other}"),
    }
}

fn fixture_parts() -> SnapshotParts {
    SnapshotParts {
        fac: fixture("fac"),
        ix: fixture("ix"),
        org: fixture("org"),
        net: fixture("net"),
        carrier: fixture("carrier"),
        netfac: fixture("netfac"),
        netixlan: fixture("netixlan"),
        carrierfac: fixture("carrierfac"),
        ixfac: fixture("ixfac"),
    }
}

fn fixture_batch() -> SnapshotBatch {
    peeringdb::parse_snapshot_batch(&fixture_parts()).unwrap()
}

fn expected_file_sha256() -> String {
    expected_file_sha256_with(&[])
}

fn expected_file_sha256_with(overrides: &[(&str, &[u8])]) -> String {
    let mut lines = String::new();
    let mut names: Vec<&str> = peeringdb::SNAPSHOT_OBJECTS.to_vec();
    names.sort();
    for name in names {
        let body = overrides
            .iter()
            .find(|(object, _)| *object == name)
            .map(|(_, bytes)| (*bytes).to_vec())
            .unwrap_or_else(|| fixture(name));
        let sha = hex::encode(Sha256::digest(body));
        lines.push_str(&format!("{name}:{sha}\n"));
    }
    hex::encode(Sha256::digest(lines.as_bytes()))
}

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body,
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn not_modified() -> Self {
        Self::status("304 Not Modified")
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

struct MockHttp {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockHttp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockHttp {
    async fn start(handler: impl Fn(&str) -> MockReply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = captured.clone();
                let handler = handler.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().unwrap().push(request.clone());
                    let reply = handler(&request);
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn request_header(request: &str, header: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(header)
            .then(|| value.trim().to_string())
    })
}

fn object_from_request(request: &str) -> String {
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default();
    target
        .trim_start_matches('/')
        .strip_suffix("-0.json")
        .unwrap_or_default()
        .to_string()
}

async fn configure_source(
    pool: &PgPool,
    source_key: &str,
    url: Option<&str>,
    refresh_interval_secs: i32,
    daily_budget: i32,
) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false,
             bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = $3
         WHERE key = $4",
    )
    .bind(url)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .bind(source_key)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "source {source_key} must exist");
}

async fn open_budget_gate(pool: &PgPool, source_key: &str) {
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = $1",
    )
    .bind(source_key)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_cache
         SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = $1",
    )
    .bind(source_key)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_cities(pool: &PgPool) {
    for (country, key, name, lat, lon, external) in [
        (
            "PL",
            "pl:warszawa-1",
            "Warszawa",
            52.2297_f64,
            21.0122_f64,
            "1",
        ),
        ("PL", "pl:krakow-2", "Kraków", 50.0647, 19.9450, "2"),
        ("DE", "de:berlin-3", "Berlin", 52.5200, 13.4050, "3"),
    ] {
        sqlx::query(
            "INSERT INTO network_cities
                 (country_code, city_key, name, normalized_name, location,
                  population, timezone, source_key, external_id)
             VALUES ($1, $2, $3, rf_unaccent(lower($3)),
                     ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                     1000, 'Europe/Warsaw', 'GEONAMES', $6)",
        )
        .bind(country)
        .bind(key)
        .bind(name)
        .bind(lon)
        .bind(lat)
        .bind(external)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn assert_forbidden_absent(pool: &PgPool) {
    for value in FORBIDDEN {
        let pattern = format!("%{value}%");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM (
                 SELECT row_to_json(n)::text AS j FROM network_operators n
                 UNION ALL SELECT row_to_json(f)::text FROM network_facilities f
                 UNION ALL SELECT row_to_json(i)::text FROM network_ixps i
                 UNION ALL SELECT row_to_json(o)::text FROM network_facility_operators o
                 UNION ALL SELECT row_to_json(m)::text FROM network_ixp_members m
                 UNION ALL SELECT row_to_json(x)::text FROM network_ixp_facilities x
                 UNION ALL SELECT row_to_json(r)::text FROM network_import_runs r
                 UNION ALL SELECT row_to_json(c)::text FROM fetch_cache c
             ) s WHERE j LIKE $1",
        )
        .bind(&pattern)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(count, 0, "forbidden value {value:?} must not be stored");
    }
}

async fn assert_other_tables_untouched(pool: &PgPool) {
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_sites),
                (SELECT count(*) FROM stations),
                (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM admin_boundaries)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_full_batch_writes_allowlisted_rows_relations_aggregates_and_import_run(
    pool: PgPool,
) {
    seed_cities(&pool).await;
    sqlx::query(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, operator_type)
         VALUES ('RIPE_ATLAS', 'other:1', 'Other Source', 'other source', 'OTHER')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let batch = fixture_batch();
    assert_eq!(batch.generated, Some(1_766_000_000));
    let stats = peeringdb::run_peeringdb_with_batch(&pool, &batch)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert!(stats.changed > 0);
    assert!(!stats.skipped);

    let operators: Vec<(
        String,
        String,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<Vec<String>>,
        Option<i32>,
        Option<i32>,
    )> = sqlx::query_as(
        "SELECT external_id, operator_type, asn, info_traffic, info_scope,
                info_types, info_prefixes4, info_prefixes6
         FROM network_operators WHERE source_key = 'PEERINGDB' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let external_ids: Vec<&str> = operators.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(
        external_ids,
        vec![
            "carrier:30",
            "net:100",
            "net:101",
            "org:1",
            "org:2",
            "org:4"
        ]
    );
    let net100 = operators.iter().find(|row| row.0 == "net:100").unwrap();
    assert_eq!(net100.1, "NETWORK");
    assert_eq!(net100.2, Some(64500));
    assert_eq!(net100.3.as_deref(), Some("1-5Gbps"));
    assert_eq!(net100.4.as_deref(), Some("Europe"));
    assert_eq!(
        net100.5.as_deref(),
        Some(["NSP".to_string(), "Content".to_string()].as_slice())
    );
    assert_eq!(net100.6, Some(100));
    assert_eq!(net100.7, Some(20));
    let net101 = operators.iter().find(|row| row.0 == "net:101").unwrap();
    assert_eq!(net101.3, None);
    assert_eq!(net101.4, None);
    assert_eq!(net101.5.as_deref(), Some(["NSP".to_string()].as_slice()));
    assert_eq!(net101.6, None);
    assert_eq!(net101.7, Some(10));
    let org1 = operators.iter().find(|row| row.0 == "org:1").unwrap();
    assert_eq!(org1.1, "OTHER");
    let carrier = operators.iter().find(|row| row.0 == "carrier:30").unwrap();
    assert_eq!(carrier.1, "CARRIER");

    let ratio_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_name = 'network_operators' AND column_name = 'info_ratio'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ratio_columns, 0, "info_ratio is never stored");

    let facilities: Vec<(
        String,
        String,
        String,
        String,
        String,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        bool,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT external_id, name, country_code, facility_type, status,
                net_count, ix_count, carrier_count, city_name,
                city_id IS NOT NULL, ST_AsText(location)
         FROM network_facilities WHERE source_key = 'PEERINGDB' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(facilities.len(), 4);
    let fac10 = facilities.iter().find(|row| row.0 == "fac:10").unwrap();
    assert_eq!(fac10.1, "Test Data Center A");
    assert_eq!(fac10.2, "PL");
    assert_eq!(fac10.3, "COLOCATION");
    assert_eq!(fac10.4, "ACTIVE");
    assert_eq!((fac10.5, fac10.6, fac10.7), (Some(2), Some(1), Some(0)));
    assert_eq!(fac10.8.as_deref(), Some("Warszawa"));
    assert!(fac10.9, "fac:10 city is matched");
    assert_eq!(fac10.10.as_deref(), Some("POINT(21.0122 52.2297)"));
    let fac11 = facilities.iter().find(|row| row.0 == "fac:11").unwrap();
    assert_eq!(fac11.4, "PLANNED");
    assert_eq!(fac11.10.as_deref(), Some("POINT(13.405 52.52)"));
    let fac13 = facilities.iter().find(|row| row.0 == "fac:13").unwrap();
    assert_eq!(fac13.1, "Test Carrier PoP");
    assert!(fac13.9);
    let fac14 = facilities.iter().find(|row| row.0 == "fac:14").unwrap();
    assert_eq!(fac14.8.as_deref(), Some("Gdańsk"));
    assert!(!fac14.9, "unmatched city leaves city_id NULL");
    assert_eq!(
        fac14.10, None,
        "missing coordinates never fabricate a point"
    );
    assert!(!facilities.iter().any(|row| row.0 == "fac:12"));
    let facility_precision: String = sqlx::query_scalar(
        "SELECT location_precision FROM network_facilities
         WHERE source_key = 'PEERINGDB' AND external_id = 'fac:14'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(facility_precision, "UNKNOWN");
    let fac10_precision: String = sqlx::query_scalar(
        "SELECT location_precision FROM network_facilities
         WHERE source_key = 'PEERINGDB' AND external_id = 'fac:10'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fac10_precision, "EXACT_PUBLIC");

    let ixps: Vec<(String, String, String, Option<String>, bool, String, String)> = sqlx::query_as(
        "SELECT external_id, name, country_code, ST_AsText(location),
                city_id IS NOT NULL, location_precision, status
         FROM network_ixps WHERE source_key = 'PEERINGDB' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ixps.len(), 2);
    let ix20 = ixps.iter().find(|row| row.0 == "ix:20").unwrap();
    assert_eq!(ix20.1, "TEST-IX-A");
    assert_eq!(ix20.2, "PL");
    assert_eq!(ix20.3, None, "IXP location is always NULL");
    assert!(ix20.4);
    assert_eq!(ix20.5, "CITY");
    assert_eq!(ix20.6, "ACTIVE");
    let ix21 = ixps.iter().find(|row| row.0 == "ix:21").unwrap();
    assert_eq!(ix21.2, "DE");
    assert!(ix21.4);
    assert!(!ixps.iter().any(|row| row.0 == "ix:22"));

    let facility_operators: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT f.external_id, o.external_id, fo.role
         FROM network_facility_operators fo
         JOIN network_facilities f ON f.id = fo.facility_id
         JOIN network_operators o ON o.id = fo.operator_id
         WHERE fo.source_key = 'PEERINGDB' AND fo.active
         ORDER BY f.external_id, o.external_id, fo.role",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        facility_operators,
        vec![
            (
                "fac:10".to_string(),
                "net:100".to_string(),
                "NETWORK".to_string()
            ),
            (
                "fac:10".to_string(),
                "net:101".to_string(),
                "NETWORK".to_string()
            ),
            ("fac:10".to_string(), "org:1".to_string(), "IXP".to_string()),
            (
                "fac:11".to_string(),
                "net:101".to_string(),
                "NETWORK".to_string()
            ),
            ("fac:11".to_string(), "org:2".to_string(), "IXP".to_string()),
            (
                "fac:13".to_string(),
                "carrier:30".to_string(),
                "CARRIER".to_string()
            ),
        ]
    );

    let ixp_facilities: Vec<(String, String)> = sqlx::query_as(
        "SELECT i.external_id, f.external_id
         FROM network_ixp_facilities x
         JOIN network_ixps i ON i.id = x.ixp_id
         JOIN network_facilities f ON f.id = x.facility_id
         WHERE x.source_key = 'PEERINGDB' AND x.active
         ORDER BY i.external_id, f.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        ixp_facilities,
        vec![
            ("ix:20".to_string(), "fac:10".to_string()),
            ("ix:21".to_string(), "fac:11".to_string()),
        ]
    );

    let members: Vec<(String, String, i32, i32, i32, i64, i64)> = sqlx::query_as(
        "SELECT i.external_id, o.external_id, m.port_count, m.operational_port_count,
                m.rs_peer_port_count, m.declared_speed_mbps, m.operational_speed_mbps
         FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         JOIN network_operators o ON o.id = m.operator_id
         WHERE m.source_key = 'PEERINGDB' AND m.active
         ORDER BY i.external_id, o.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        members,
        vec![
            (
                "ix:20".to_string(),
                "net:100".to_string(),
                2,
                1,
                1,
                140_000,
                100_000
            ),
            (
                "ix:21".to_string(),
                "net:101".to_string(),
                1,
                1,
                0,
                10_000,
                10_000
            ),
        ]
    );

    let runs: Vec<(
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
    )> = sqlx::query_as(
        "SELECT source_key, import_kind, dataset_name, dataset_version, file_sha256, record_counts
         FROM network_import_runs ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].0, "PEERINGDB");
    assert_eq!(runs[0].1, "FACILITIES");
    assert_eq!(runs[0].2, "peeringdb-daily-snapshot");
    assert_eq!(runs[0].3.as_deref(), Some("1766000000"));
    assert_eq!(runs[0].4.as_deref(), Some(expected_file_sha256().as_str()));
    for key in [
        "fac",
        "ix",
        "org",
        "net",
        "carrier",
        "netfac",
        "netixlan",
        "carrierfac",
        "ixfac",
        "ixp_facilities",
        "ixp_member_aggregates",
    ] {
        assert!(runs[0].5.get(key).is_some(), "record_counts has {key}");
    }
    let status: String =
        sqlx::query_scalar("SELECT status FROM network_import_runs WHERE source_key = 'PEERINGDB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "SUCCEEDED");

    assert_forbidden_absent(&pool).await;
    assert_other_tables_untouched(&pool).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_second_run_soft_deletes_only_missing_peeringdb_rows(pool: PgPool) {
    seed_cities(&pool).await;
    sqlx::query(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, operator_type)
         VALUES ('RIPE_ATLAS', 'other:1', 'Other Source', 'other source', 'OTHER')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let first = fixture_batch();
    peeringdb::run_peeringdb_with_batch(&pool, &first)
        .await
        .unwrap();

    let mut second = first;
    second.fac.retain(|row| row.id != 13);
    second.carrier.retain(|row| row.id != 30);
    second.net.retain(|row| row.id != 101);
    second
        .netfac
        .retain(|row| row.fac_id != 11 && row.fac_id != 10 || row.net_id == 100);
    second.netixlan.retain(|row| row.net_id != 101);
    second.carrierfac.retain(|row| row.carrier_id != 30);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    peeringdb::run_peeringdb_with_batch(&pool, &second)
        .await
        .unwrap();

    let inactive_fac: bool = sqlx::query_scalar(
        "SELECT active FROM network_facilities WHERE source_key = 'PEERINGDB' AND external_id = 'fac:13'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!inactive_fac);
    let active_fac: bool = sqlx::query_scalar(
        "SELECT active FROM network_facilities WHERE source_key = 'PEERINGDB' AND external_id = 'fac:10'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(active_fac);
    for external in ["carrier:30", "net:101"] {
        let active: bool = sqlx::query_scalar(
            "SELECT active FROM network_operators WHERE source_key = 'PEERINGDB' AND external_id = $1",
        )
        .bind(external)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!active, "{external} is soft-deleted");
    }
    let inactive_presence: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_facility_operators fo
         JOIN network_facilities f ON f.id = fo.facility_id
         JOIN network_operators o ON o.id = fo.operator_id
         WHERE fo.source_key = 'PEERINGDB' AND fo.active
           AND ((f.external_id = 'fac:13' OR o.external_id = 'carrier:30')
                OR (f.external_id = 'fac:11' AND o.external_id = 'net:101'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive_presence, 0);
    let inactive_member: bool = sqlx::query_scalar(
        "SELECT m.active FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         JOIN network_operators o ON o.id = m.operator_id
         WHERE m.source_key = 'PEERINGDB' AND i.external_id = 'ix:21' AND o.external_id = 'net:101'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!inactive_member);
    let other_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_operators WHERE source_key = 'RIPE_ATLAS' AND external_id = 'other:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_active, "other sources are never touched");
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 2);
    assert_other_tables_untouched(&pool).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_disabled_gate_makes_no_http_or_writes(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'PEERINGDB'")
        .execute(&pool)
        .await
        .unwrap();
    let mock = MockHttp::start(|_| MockReply::ok(fixture("fac"))).await;
    let client = reqwest::Client::new();
    let stats = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .expect("disabled gate returns skipped without network");
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert!(mock.requests().is_empty());
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_operators),
                (SELECT count(*) FROM network_facilities),
                (SELECT count(*) FROM network_ixps),
                (SELECT count(*) FROM fetch_cache),
                (SELECT count(*) FROM network_import_runs)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0, 0, 0));
    let budget: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_budget")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(budget, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_http_200_then_all_304_cache_contract(pool: PgPool) {
    seed_cities(&pool).await;
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let object = object_from_request(request);
            let etag = format!("\"{object}-v1\"");
            if *mode.lock().unwrap() >= 1
                && request_header(request, "If-None-Match").as_deref() == Some(etag.as_str())
            {
                return MockReply::not_modified();
            }
            MockReply::ok(fixture(&object))
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();

    let stats = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert_eq!(mock.requests().len(), 9);
    let keys: Vec<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT request_key, status, etag, last_modified, content_sha256
         FROM fetch_cache WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(keys.len(), 9);
    let expected_keys: Vec<String> = {
        let mut names: Vec<String> = peeringdb::SNAPSHOT_OBJECTS
            .iter()
            .map(|object| format!("peeringdb:{object}:0"))
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        keys.iter().map(|row| row.0.clone()).collect::<Vec<_>>(),
        expected_keys
    );
    for row in &keys {
        assert_eq!(row.1, "OK");
        assert!(
            row.2
                .as_deref()
                .is_some_and(|value| value.ends_with("-v1\""))
        );
        assert!(row.3.is_some());
        assert_eq!(row.4.as_deref().map(str::len), Some(64));
    }
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'PEERINGDB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation covers all 9 objects");

    let domain_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM network_facilities),
             (SELECT max(fetched_at) FROM network_ixps),
             (SELECT max(fetched_at) FROM network_operators),
             (SELECT max(fetched_at) FROM network_ixp_members)
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let runs_before: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    let fresh_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    let requests = mock.requests();
    assert_eq!(requests.len(), 18);
    for request in &requests[9..] {
        assert!(
            request_header(request, "If-None-Match").is_some(),
            "304 requires conditional headers: {request}"
        );
    }
    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(statuses.len(), 9);
    assert!(statuses.iter().all(|row| row.1 == "NOT_MODIFIED"));
    let domain_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM network_facilities),
             (SELECT max(fetched_at) FROM network_ixps),
             (SELECT max(fetched_at) FROM network_operators),
             (SELECT max(fetched_at) FROM network_ixp_members)
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(domain_after, domain_before, "all 304 skips domain rewrite");
    let runs_after: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs_after, runs_before, "all 304 writes no import run");
    let fresh_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh_after > fresh_before, "all 304 refreshes freshness");
    let active: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM network_facilities WHERE active)
                + (SELECT count(*) FROM network_ixps WHERE active)
                + (SELECT count(*) FROM network_operators WHERE active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active, 4 + 2 + 6);

    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE request_key LIKE '%http%' OR request_key LIKE '%?%'
            OR coalesce(etag, '') LIKE '%secret%' OR coalesce(last_modified, '') LIKE '%secret%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
    assert_forbidden_absent(&pool).await;
    assert_other_tables_untouched(&pool).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_all_304_via_run_once_refreshes_heartbeat(pool: PgPool) {
    seed_cities(&pool).await;
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let object = object_from_request(request);
            let etag = format!("\"{object}-v1\"");
            if *mode.lock().unwrap() >= 1
                && request_header(request, "If-None-Match").as_deref() == Some(etag.as_str())
            {
                return MockReply::not_modified();
            }
            MockReply::ok(fixture(&object)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::PeeringDb)
        .await
        .unwrap()
        .unwrap();
    let first_finished: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_finished_at FROM worker_heartbeats WHERE worker = 'c13-peeringdb'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = run_once(&pool, &store, WorkerSource::PeeringDb)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    let (status, finished, runs): (String, DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT h.status, h.last_finished_at,
                (SELECT count(*) FROM worker_runs WHERE worker = 'c13-peeringdb')
         FROM worker_heartbeats h WHERE h.worker = 'c13-peeringdb'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(finished > first_finished);
    assert_eq!(runs, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_mixed_200_304_updates_only_changed_object_and_preserves_others(pool: PgPool) {
    seed_cities(&pool).await;
    let mut fac_v2: Value = serde_json::from_slice(&fixture("fac")).unwrap();
    fac_v2["data"][0]["name"] = json!("Test Data Center A v2");
    fac_v2["meta"]["generated"] = json!(1_766_000_100_i64);
    let fac_v2 = Arc::new(serde_json::to_vec(&fac_v2).unwrap());
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let fac_v2 = fac_v2.clone();
        move |request| {
            let object = object_from_request(request);
            let current = *mode.lock().unwrap();
            let conditional = request_header(request, "If-None-Match");
            if current == 0 {
                return MockReply::ok(fixture(&object))
                    .with_header("ETag", &format!("\"{object}-v1\""));
            }
            if object == "fac" {
                return MockReply::ok(fac_v2.as_ref().clone()).with_header("ETag", "\"fac-v2\"");
            }
            let etag = format!("\"{object}-v1\"");
            if conditional.as_deref() == Some(etag.as_str()) {
                return MockReply::not_modified();
            }
            MockReply::ok(fixture(&object)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();

    let fac_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_facilities WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ix_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let operator_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_operators WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let member_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixp_members WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let stats = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    let fac10: (String, DateTime<Utc>, bool) = sqlx::query_as(
        "SELECT name, fetched_at, active FROM network_facilities
         WHERE source_key = 'PEERINGDB' AND external_id = 'fac:10'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fac10.0, "Test Data Center A v2");
    assert!(fac10.1 > fac_before);
    assert!(fac10.2);
    let fac14_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_facilities WHERE source_key = 'PEERINGDB' AND external_id = 'fac:14'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fac14_active);
    let ix_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ix_after, ix_before, "304 IXPs are not rewritten");
    let operator_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_operators WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        operator_after, operator_before,
        "304 operators are not rewritten"
    );
    let member_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixp_members WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        member_after, member_before,
        "304 relations are not rewritten"
    );
    let runs: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT dataset_version, file_sha256 FROM network_import_runs ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        runs.iter().map(|row| row.0.clone()).collect::<Vec<_>>(),
        vec![
            Some("1766000000".to_string()),
            Some("1766000100".to_string())
        ]
    );
    assert_eq!(
        runs[0].1.as_deref(),
        Some(expected_file_sha256().as_str()),
        "full 200 snapshot digest covers all nine objects"
    );
    let expected_mixed = expected_file_sha256_with(&[("fac", fac_v2.as_ref().as_slice())]);
    assert_eq!(
        runs[1].1.as_deref(),
        Some(expected_mixed.as_str()),
        "mixed 200/304 digest includes changed and cached 304 hashes for all nine objects"
    );
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let fac_row = cache.iter().find(|row| row.0 == "peeringdb:fac:0").unwrap();
    assert_eq!(fac_row.1, "OK");
    assert_eq!(fac_row.2.as_deref(), Some("\"fac-v2\""));
    let not_modified = cache.iter().filter(|row| row.1 == "NOT_MODIFIED").count();
    assert_eq!(not_modified, 8);
    let inactive: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM network_facilities WHERE NOT active)
                + (SELECT count(*) FROM network_ixps WHERE NOT active)
                + (SELECT count(*) FROM network_operators WHERE NOT active)
                + (SELECT count(*) FROM network_ixp_members WHERE NOT active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive, 0, "304 objects are never soft-deleted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_object_error_records_only_that_key_and_commits_nothing(pool: PgPool) {
    seed_cities(&pool).await;
    let mut fac_v2: Value = serde_json::from_slice(&fixture("fac")).unwrap();
    fac_v2["data"][0]["name"] = json!("Must Not Commit");
    let fac_v2 = Arc::new(serde_json::to_vec(&fac_v2).unwrap());
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let fac_v2 = fac_v2.clone();
        move |request| {
            let object = object_from_request(request);
            if *mode.lock().unwrap() == 0 {
                return MockReply::ok(fixture(&object))
                    .with_header("ETag", &format!("\"{object}-v1\""));
            }
            match object.as_str() {
                "fac" => MockReply::ok(fac_v2.as_ref().clone()).with_header("ETag", "\"fac-v2\""),
                "ix" => MockReply::status("500 Internal Server Error"),
                _ => {
                    MockReply::ok(fixture(&object)).with_header("ETag", &format!("\"{object}-v1\""))
                }
            }
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    let fac_before: (String, DateTime<Utc>) = sqlx::query_as(
        "SELECT name, fetched_at FROM network_facilities
         WHERE source_key = 'PEERINGDB' AND external_id = 'fac:10'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ix_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    let requests_before = mock.requests().len();
    let error = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .expect_err("ix 500 aborts the run");
    assert!(error.to_string().contains("500"), "{error}");
    assert_eq!(
        mock.requests().len() - requests_before,
        4,
        "fac 200 plus three ix attempts before abort"
    );
    let fac_after: (String, DateTime<Utc>) = sqlx::query_as(
        "SELECT name, fetched_at FROM network_facilities
         WHERE source_key = 'PEERINGDB' AND external_id = 'fac:10'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        fac_after, fac_before,
        "changed fac is not committed on sibling failure"
    );
    let ix_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ix_after, ix_before);
    let fac_cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'PEERINGDB' AND request_key = 'peeringdb:fac:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        fac_cache,
        ("OK".to_string(), Some("\"fac-v1\"".to_string()))
    );
    let ix_cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PEERINGDB' AND request_key = 'peeringdb:ix:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ix_cache.0, "ERROR");
    assert!(ix_cache.1.is_some());
    let statuses: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache WHERE source_key = 'PEERINGDB'
         AND status IN ('OK', 'NOT_MODIFIED')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(statuses, 8, "uncommitted sibling success is not applied");
    let ix_etag: Option<String> = sqlx::query_scalar(
        "SELECT etag FROM fetch_cache
         WHERE source_key = 'PEERINGDB' AND request_key = 'peeringdb:ix:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        ix_etag.as_deref(),
        Some("\"ix-v1\""),
        "failing object keeps its previous validator for retry"
    );
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 1);
    let inactive: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM network_facilities WHERE NOT active)
                + (SELECT count(*) FROM network_ixps WHERE NOT active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive, 0, "failure never soft-deletes");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_parse_error_on_first_run_records_only_failing_key_and_no_rows(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let object = object_from_request(request);
        if object == "net" {
            return MockReply::ok(b"not json".to_vec());
        }
        MockReply::ok(fixture(&object))
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    let error = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .expect_err("bad net JSON aborts");
    assert!(
        error.to_string().contains("JSON") || error.to_string().contains("json"),
        "{error}"
    );
    assert_eq!(
        mock.requests().len(),
        4,
        "fac, ix, org then net parse fails"
    );
    let rows: Vec<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        1,
        "successes before parse failure are not recorded"
    );
    assert_eq!(rows[0].0, "peeringdb:net:0");
    assert_eq!(rows[0].1, "ERROR");
    assert!(rows[0].2.is_some());
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_operators),
                (SELECT count(*) FROM network_facilities),
                (SELECT count(*) FROM network_ixps),
                (SELECT count(*) FROM network_import_runs)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_304_without_previous_snapshot_is_an_error(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::not_modified()).await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    let error = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .expect_err("304 on a fresh database cannot restore body");
    assert!(
        error.to_string().contains("304") || error.to_string().contains("snapshot"),
        "{error}"
    );
    let rows: Vec<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "peeringdb:fac:0");
    assert_eq!(rows[0].1, "ERROR");
    assert!(rows[0].2.is_some());
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_facilities),
                (SELECT count(*) FROM network_operators),
                (SELECT count(*) FROM network_import_runs)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_budget_exhaustion_and_production_interval_skip_without_http_or_writes(
    pool: PgPool,
) {
    let mock = MockHttp::start(|request| {
        let object = object_from_request(request);
        MockReply::ok(fixture(&object)).with_header("ETag", &format!("\"{object}-v1\""))
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 3600, 20).await;
    let client = reqwest::Client::new();
    let stats = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert_eq!(mock.requests().len(), 9);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'PEERINGDB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one reservation covers 9 objects");
    let second = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(second.skipped);
    assert_eq!(second.seen, 0);
    assert_eq!(second.changed, 0);
    assert_eq!(
        mock.requests().len(),
        9,
        "production cadence gate blocks the immediate second run"
    );

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'PEERINGDB'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'PEERINGDB'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM network_import_runs WHERE source_key = 'PEERINGDB'")
        .execute(&pool)
        .await
        .unwrap();
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 0).await;
    let requests_before = mock.requests().len();
    let exhausted = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(exhausted.skipped);
    assert_eq!(exhausted.seen, 0);
    assert_eq!(exhausted.changed, 0);
    assert_eq!(mock.requests().len(), requests_before);
    let budget_used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'PEERINGDB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget_used, 0);
    let cache: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_cache")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cache, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_rate_limit_moves_budget_gate_and_writes_nothing(pool: PgPool) {
    let mock = MockHttp::start(|_| {
        MockReply::status("429 Too Many Requests").with_header("Retry-After", "120")
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    let error = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .expect_err("429 aborts the run");
    assert!(error.to_string().contains("429"), "{error}");
    assert_eq!(
        mock.requests().len(),
        1,
        "long Retry-After aborts immediately"
    );
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PEERINGDB' AND request_key = 'peeringdb:fac:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "RATE_LIMITED");
    assert!(row.1.is_some());
    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(budget_next.is_some());
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_facilities),
                (SELECT count(*) FROM fetch_cache)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 1));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_retries_transient_objects_within_per_run_cap(pool: PgPool) {
    seed_cities(&pool).await;
    let attempts = Arc::new(Mutex::new(HashMap::<String, u32>::new()));
    let mock = MockHttp::start({
        let attempts = attempts.clone();
        move |request| {
            let object = object_from_request(request);
            let mut attempts = attempts.lock().unwrap();
            let count = attempts.entry(object.clone()).or_insert(0);
            *count += 1;
            if *count < 3 {
                return MockReply::status("503 Service Unavailable");
            }
            MockReply::ok(fixture(&object)).with_header("ETag", &format!("\"{object}-v1\""))
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    let stats = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert_eq!(
        mock.requests().len(),
        peeringdb::MAX_REQUESTS_PER_RUN,
        "all 9 objects need 3 attempts and fit the 27 request cap"
    );
    let cache_status: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache WHERE source_key = 'PEERINGDB' AND status = 'OK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_status, 9);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'PEERINGDB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1);
}

use std::collections::HashMap;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_from_dir_offline_imports_and_disabled_gate_blocks(pool: PgPool) {
    seed_cities(&pool).await;
    let dir = Path::new("tests/fixtures/peeringdb");
    let stats = peeringdb::run_peeringdb_from_dir(&pool, dir).await.unwrap();
    assert!(stats.seen > 0);
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_facilities WHERE active),
                (SELECT count(*) FROM network_ixps WHERE active),
                (SELECT count(*) FROM network_operators WHERE active),
                (SELECT count(*) FROM network_import_runs WHERE status = 'SUCCEEDED'),
                (SELECT count(*) FROM fetch_cache)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (4, 2, 6, 1, 0));
    let version: Option<String> = sqlx::query_scalar(
        "SELECT dataset_version FROM network_import_runs WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(version.as_deref(), Some("1766000000"));
    let sha: Option<String> = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sha.as_deref(), Some(expected_file_sha256().as_str()));

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'PEERINGDB'")
        .execute(&pool)
        .await
        .unwrap();
    let client = reqwest::Client::new();
    let blocked = peeringdb::run_peeringdb(&pool, &client, "http://127.0.0.1:1")
        .await
        .unwrap();
    assert!(blocked.skipped);
    let blocked_dir = peeringdb::run_peeringdb_from_dir(&pool, dir).await.unwrap();
    assert!(blocked_dir.skipped);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 1);
    let _ = HashSet::<String>::new();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_request_cap_exhaustion_records_error(pool: PgPool) {
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(peeringdb::MAX_REQUESTS_PER_RUN);
    for _ in 0..peeringdb::MAX_REQUESTS_PER_RUN {
        http_cache::acquire_request_slot(&cap, &pool, "PEERINGDB", "peeringdb:fac:0", now)
            .await
            .unwrap();
    }
    let error = http_cache::acquire_request_slot(&cap, &pool, "PEERINGDB", "peeringdb:fac:0", now)
        .await
        .expect_err("the 28th request exceeds the documented per-run cap");
    assert!(http_cache::is_request_cap_exceeded(&error).is_some());
    assert!(error.to_string().contains("request cap"), "{error}");
    assert_eq!(cap.used(), peeringdb::MAX_REQUESTS_PER_RUN);
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'PEERINGDB' AND request_key = 'peeringdb:fac:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_mixed_net_change_preserves_304_objects_and_updates_net_info(pool: PgPool) {
    seed_cities(&pool).await;
    let mut net_v2: Value = serde_json::from_slice(&fixture("net")).unwrap();
    net_v2["data"][0]["info_traffic"] = json!("5-10Gbps");
    let net_v2 = Arc::new(serde_json::to_vec(&net_v2).unwrap());
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let net_v2 = net_v2.clone();
        move |request| {
            let object = object_from_request(request);
            if *mode.lock().unwrap() == 0 {
                return MockReply::ok(fixture(&object))
                    .with_header("ETag", &format!("\"{object}-v1\""));
            }
            if object == "net" {
                return MockReply::ok(net_v2.as_ref().clone()).with_header("ETag", "\"net-v2\"");
            }
            let etag = format!("\"{object}-v1\"");
            if request_header(request, "If-None-Match").as_deref() == Some(etag.as_str()) {
                return MockReply::not_modified();
            }
            MockReply::ok(fixture(&object)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    let fac_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_facilities WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    let traffic: Option<String> = sqlx::query_scalar(
        "SELECT info_traffic FROM network_operators
         WHERE source_key = 'PEERINGDB' AND external_id = 'net:100'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(traffic.as_deref(), Some("5-10Gbps"));
    let fac_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_facilities WHERE source_key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fac_after, fac_before, "304 facilities remain untouched");
    let members: Vec<(i32, i64)> = sqlx::query_as(
        "SELECT port_count, declared_speed_mbps FROM network_ixp_members
         WHERE source_key = 'PEERINGDB' AND active ORDER BY declared_speed_mbps DESC",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(members, vec![(2, 140_000), (1, 10_000)]);
    let inactive: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM network_facilities WHERE NOT active)
                + (SELECT count(*) FROM network_operators WHERE NOT active)
                + (SELECT count(*) FROM network_ixp_members WHERE NOT active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peeringdb_identical_200_hash_skips_domain_rewrite_and_records_not_modified(pool: PgPool) {
    seed_cities(&pool).await;
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let object = object_from_request(request);
            let etag = if *mode.lock().unwrap() == 0 {
                format!("\"{object}-v1\"")
            } else {
                format!("\"{object}-v2\"")
            };
            MockReply::ok(fixture(&object)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, "PEERINGDB", Some(&mock.base_url), 0, 20).await;
    let client = reqwest::Client::new();
    let first = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(first.seen > 0);
    let domain_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM network_facilities),
             (SELECT max(fetched_at) FROM network_ixps),
             (SELECT max(fetched_at) FROM network_operators),
             (SELECT max(fetched_at) FROM network_ixp_members)
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let runs_before: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();

    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "PEERINGDB").await;
    let second = peeringdb::run_peeringdb(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    let domain_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM network_facilities),
             (SELECT max(fetched_at) FROM network_ixps),
             (SELECT max(fetched_at) FROM network_operators),
             (SELECT max(fetched_at) FROM network_ixp_members)
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        domain_after, domain_before,
        "identical 200 bodies do not rewrite domain rows"
    );
    let runs_after: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs_after, runs_before, "identical 200 skips import runs");
    let cache: Vec<(String, String, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT request_key, status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'PEERINGDB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 9);
    for (key, status, etag, hash_len) in &cache {
        assert_eq!(status, "NOT_MODIFIED", "{key}");
        assert!(
            etag.as_deref()
                .is_some_and(|value| value.ends_with("-v1\"")),
            "hash-unchanged 200 retains prior validator for {key}: {etag:?}"
        );
        assert_eq!(*hash_len, Some(64), "{key}");
    }
}
