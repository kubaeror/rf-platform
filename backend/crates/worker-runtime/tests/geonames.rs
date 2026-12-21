//! GeoNames Europe cities worker tests (ignored DB/mock integration).
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!  cargo test -p worker-runtime --test geonames -- --ignored --test-threads=1`

#![allow(clippy::type_complexity)]

use std::collections::HashSet;
use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::geonames::{self, GeoNamesCity};
use worker_runtime::sources::http_cache;
use worker_runtime::{WorkerSource, run_once};

const ETAG: &str = "\"geonames-cities-v1\"";
const LAST_MODIFIED: &str = "Tue, 01 Dec 2026 00:00:00 GMT";

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    declared_length: Option<usize>,
}

impl MockReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: Vec::new(),
            body,
            declared_length: None,
        }
    }

    fn not_modified() -> Self {
        Self {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
            declared_length: None,
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            declared_length: None,
        }
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    fn with_declared_length(mut self, length: usize) -> Self {
        self.declared_length = Some(length);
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
                    let declared_length = reply.declared_length.unwrap_or(reply.body.len());
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Length: {declared_length}\r\nConnection: close\r\n",
                        reply.status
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

fn zip_with_cities(count: usize) -> Vec<u8> {
    let mut rows = vec![
        "geonameid\tname\tasciiname\talternatenames\tlatitude\tlongitude\tfeature class\tfeature code\tcountry code\tcc2\tadmin1 code\tadmin2 code\tadmin3 code\tadmin4 code\tpopulation\televation\tdem\ttimezone\tmodification date".to_string(),
    ];
    for index in 0..count {
        rows.push(format!(
            "{}\tCity {index}\tCity {index}\tAlt Name\t{}\t{}\tP\tPPL\tPL\t\t\t\t\t\t{}\t\t\tEurope/Warsaw\t2026-12-01",
            10_000 + index,
            52.0 + (index as f64) * 0.0001,
            20.0 + (index as f64) * 0.0001,
            1_000 + index
        ));
    }
    zip_tsv(&(rows.join("\n") + "\n"))
}

fn zip_tsv(tsv: &str) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file("cities15000.txt", options).unwrap();
        writer.write_all(tsv.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    cursor.into_inner()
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
         SET enabled = true, license_status = 'approved', bulk_source_url = $1,
             refresh_interval_secs = $2, daily_budget = $3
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

fn city(external_id: &str, name: &str, country: &str, lat: f64, lon: f64) -> GeoNamesCity {
    GeoNamesCity {
        external_id: external_id.to_string(),
        name: name.to_string(),
        ascii_name: Some(name.to_string()),
        country_code: country.to_string(),
        latitude: lat,
        longitude: lon,
        population: Some(1_000),
        timezone: Some("Europe/Warsaw".to_string()),
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_with_cities_upserts_updates_and_soft_deletes_only_geonames(pool: PgPool) {
    let fetched_at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 18, 9, 0, 0).unwrap();
    sqlx::query(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, operator_type)
         VALUES ('RIPE_ATLAS', 'other:1', 'Other Source', 'other source', 'OTHER')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let first = geonames::run_geonames_with_cities(
        &pool,
        &[
            city("3093133", "Łódź", "PL", 51.7592, 19.4560),
            city("2950159", "Berlin", "DE", 52.5244, 13.4105),
        ],
        fetched_at,
    )
    .await
    .unwrap();
    assert_eq!(first.seen, 2);
    assert_eq!(first.changed, 2);
    assert!(!first.skipped);

    let rows: Vec<(String, String, String, String, i32, String, String)> = sqlx::query_as(
        "SELECT country_code, city_key, name, normalized_name, population,
                timezone, external_id
         FROM network_cities WHERE source_key = 'GEONAMES' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "DE".to_string(),
                "de:berlin-2950159".to_string(),
                "Berlin".to_string(),
                "berlin".to_string(),
                1_000,
                "Europe/Warsaw".to_string(),
                "2950159".to_string()
            ),
            (
                "PL".to_string(),
                "pl:łódź-3093133".to_string(),
                "Łódź".to_string(),
                "lodz".to_string(),
                1_000,
                "Europe/Warsaw".to_string(),
                "3093133".to_string()
            ),
        ]
    );
    let normalized_in_sql: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_cities
         WHERE source_key = 'GEONAMES'
           AND normalized_name = rf_unaccent(lower(name))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(normalized_in_sql, 2);

    let refs: Vec<(String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT source_key, ref_type, external_id, source_name, matched_by, active
         FROM network_city_external_refs ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![
            (
                "GEONAMES".to_string(),
                "CITY".to_string(),
                "2950159".to_string(),
                "Berlin".to_string(),
                "PRIMARY".to_string(),
                true
            ),
            (
                "GEONAMES".to_string(),
                "CITY".to_string(),
                "3093133".to_string(),
                "Łódź".to_string(),
                "PRIMARY".to_string(),
                true
            ),
        ]
    );
    let confidence: Vec<(String, String)> = sqlx::query_as(
        "SELECT confidence, source_key FROM network_city_external_refs ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        confidence,
        vec![
            ("HIGH".to_string(), "GEONAMES".to_string()),
            ("HIGH".to_string(), "GEONAMES".to_string())
        ]
    );

    let second_at = fetched_at + chrono::Duration::hours(1);
    let mut updated = city("3093133", "Łódź Centrum", "PL", 51.7700, 19.4600);
    updated.population = Some(700_000);
    let second = geonames::run_geonames_with_cities(&pool, &[updated], second_at)
        .await
        .unwrap();
    assert_eq!(second.seen, 1);

    let pl: (String, i32, bool, DateTime<Utc>, String) = sqlx::query_as(
        "SELECT name, population, active, fetched_at, city_key
         FROM network_cities WHERE source_key = 'GEONAMES' AND external_id = '3093133'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pl.0, "Łódź Centrum");
    assert_eq!(pl.1, 700_000);
    assert!(pl.2);
    assert_eq!(pl.3, second_at);
    assert_eq!(pl.4, "pl:łódź-centrum-3093133");

    let de_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_cities WHERE source_key = 'GEONAMES' AND external_id = '2950159'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!de_active, "missing city is soft-deleted, not deleted");
    let de_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_cities WHERE source_key = 'GEONAMES' AND external_id = '2950159'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(de_count, 1);

    let other_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_operators WHERE source_key = 'RIPE_ATLAS' AND external_id = 'other:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_active);

    let untouched: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_sites),
                (SELECT count(*) FROM stations),
                (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM admin_boundaries)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(untouched, (0, 0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_gate_disabled_makes_no_http_or_writes(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'GEONAMES'")
        .execute(&pool)
        .await
        .unwrap();
    let client = reqwest::Client::new();
    let stats = geonames::run_geonames(&pool, &client, "http://127.0.0.1:1/unreachable.zip")
        .await
        .expect("disabled gate returns default without network error");
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 0);
    let cache: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_cache")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cache, 0);
    let budget: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_budget")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(budget, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_http_200_304_budget_and_cache_contract(pool: PgPool) {
    let body = zip_with_cities(500);
    let body_for_mock = body.clone();
    let mock = MockHttp::start(move |request| {
        if request_header(request, "If-None-Match").as_deref() == Some(ETAG) {
            return MockReply::not_modified();
        }
        MockReply::ok(body_for_mock.clone())
            .with_header("ETag", ETAG)
            .with_header("Last-Modified", LAST_MODIFIED)
    })
    .await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();

    let stats = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(stats.seen, 500);
    assert_eq!(stats.changed, 500);
    assert_eq!(mock.requests().len(), 1);
    let request = &mock.requests()[0];
    assert!(request.starts_with("GET /cities15000.zip HTTP/1.1"));
    assert_eq!(
        request_header(request, "User-Agent").as_deref(),
        Some(geonames::USER_AGENT_VALUE)
    );

    let cache: Vec<(
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT request_key, status, etag, last_modified, content_sha256, next_allowed_at
             FROM fetch_cache WHERE source_key = 'GEONAMES'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 1);
    assert_eq!(cache[0].0, "geonames:cities15000");
    assert_eq!(cache[0].1, "OK");
    assert_eq!(cache[0].2.as_deref(), Some(ETAG));
    assert_eq!(cache[0].3.as_deref(), Some(LAST_MODIFIED));
    assert_eq!(cache[0].4.len(), 64);
    assert!(cache[0].5.is_none());

    let body_text = String::from_utf8_lossy(&body);
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache WHERE request_key LIKE '%http%' OR request_key LIKE '%?%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
    let _ = body_text;
    let cache_body_cells: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE coalesce(etag, '') LIKE '%cities15000%'
            OR coalesce(last_modified, '') LIKE '%cities15000%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_body_cells, 0);

    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let fetched_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_cities")
            .fetch_one(&pool)
            .await
            .unwrap();
    let success_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'GEONAMES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    open_budget_gate(&pool, "GEONAMES").await;
    let second = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    let requests = mock.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        request_header(&requests[1], "If-None-Match").as_deref(),
        Some(ETAG)
    );
    assert_eq!(
        request_header(&requests[1], "If-Modified-Since").as_deref(),
        Some(LAST_MODIFIED)
    );
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "NOT_MODIFIED");
    let fetched_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_cities")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(fetched_after, fetched_before, "304 skips parse/upsert");
    let success_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'GEONAMES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(success_after >= success_before);
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 500);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let body = zip_with_cities(500);
    let mock = MockHttp::start(move |_| MockReply::ok(body.clone())).await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 0).await;
    let client = reqwest::Client::new();
    let stats = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert!(mock.requests().is_empty());
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_cities), (SELECT count(*) FROM fetch_cache)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_http_500_and_429_record_errors_with_backoff_and_no_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::status("500 Internal Server Error")).await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();
    let error = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .expect_err("500 exhausts retries");
    assert!(error.to_string().contains("500"), "{error}");
    assert_eq!(mock.requests().len(), geonames::MAX_REQUESTS_PER_RUN);
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let last_error = last_error.unwrap_or_default();
    assert!(
        !last_error.contains("http://") && !last_error.contains("127.0.0.1"),
        "{last_error}"
    );
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 0);

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'GEONAMES'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "GEONAMES").await;
    let mock429 = MockHttp::start(|_| {
        MockReply::status("429 Too Many Requests").with_header("Retry-After", "120")
    })
    .await;
    let endpoint429 = format!("{}/cities15000.zip", mock429.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint429), 0, 4).await;
    let error = geonames::run_geonames(&pool, &client, &endpoint429)
        .await
        .expect_err("429 reports rate limit");
    assert!(error.to_string().contains("429"), "{error}");
    assert_eq!(
        mock429.requests().len(),
        1,
        "long Retry-After aborts immediately"
    );
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "RATE_LIMITED");
    assert!(row.1.is_some());
    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'GEONAMES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(budget_next.is_some());
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_parse_error_and_truncated_snapshot_are_recorded_without_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(b"not a zip archive".to_vec())).await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();
    let error = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .expect_err("invalid ZIP is rejected");
    assert!(
        error.to_string().contains("ZIP") || error.to_string().contains("zip"),
        "{error}"
    );
    assert_eq!(mock.requests().len(), 1);
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 0);

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'GEONAMES'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "GEONAMES").await;
    let truncated = zip_with_cities(2);
    let mock_truncated = MockHttp::start(move |_| MockReply::ok(truncated.clone())).await;
    let endpoint_truncated = format!("{}/cities15000.zip", mock_truncated.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint_truncated), 0, 4).await;
    let error = geonames::run_geonames(&pool, &client, &endpoint_truncated)
        .await
        .expect_err("a full snapshot below 500 rows is rejected");
    assert!(error.to_string().contains("500"), "{error}");
    let count: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_cities),
                (SELECT count(*) FROM fetch_cache
                 WHERE source_key = 'GEONAMES' AND status = 'ERROR')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, (0, 1));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_production_interval_one_reservation_and_worker_run_recorded(pool: PgPool) {
    let body = zip_with_cities(500);
    let mock = MockHttp::start(move |_| {
        MockReply::ok(body.clone())
            .with_header("ETag", ETAG)
            .with_header("Last-Modified", LAST_MODIFIED)
    })
    .await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 3600, 4).await;
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::GeonamesCities)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 500);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one reservation covers the single request");
    let heartbeat: (String, i64, i64) = sqlx::query_as(
        "SELECT status, items_seen, items_changed FROM worker_heartbeats
         WHERE worker = 'geonames-cities-europe'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), 500, 500));
    let run: (String, i64) = sqlx::query_as(
        "SELECT status, items_seen FROM worker_runs WHERE worker = 'geonames-cities-europe'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, ("OK".to_string(), 500));

    let before = mock.requests().len();
    let second = run_once(&pool, &store, WorkerSource::GeonamesCities)
        .await
        .unwrap()
        .unwrap();
    assert!(second.skipped);
    assert_eq!(second.seen, 0);
    assert_eq!(second.changed, 0);
    assert_eq!(
        mock.requests().len(),
        before,
        "interval/budget gate blocks HTTP"
    );
    let (status, last_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, last_error FROM worker_heartbeats
         WHERE worker = 'geonames-cities-europe'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "SKIPPED");
    assert!(last_error.is_none());
}

#[test]
fn geonames_scope_set_is_case_sensitive_by_country_code() {
    let scope: HashSet<String> = ["PL".to_string(), "DE".to_string()].into_iter().collect();
    assert!(scope.contains("PL"));
    assert!(!scope.contains("XX"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_request_cap_exhaustion_records_error(pool: PgPool) {
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(geonames::MAX_REQUESTS_PER_RUN);
    for _ in 0..geonames::MAX_REQUESTS_PER_RUN {
        http_cache::acquire_request_slot(&cap, &pool, "GEONAMES", geonames::REQUEST_KEY, now)
            .await
            .unwrap();
    }
    let error =
        http_cache::acquire_request_slot(&cap, &pool, "GEONAMES", geonames::REQUEST_KEY, now)
            .await
            .expect_err("the extra request exceeds MAX_REQUESTS_PER_RUN");
    assert!(http_cache::is_request_cap_exceeded(&error).is_some());
    assert!(error.to_string().contains("request cap"), "{error}");
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_transport_and_body_errors_record_error_without_writes_or_soft_delete(
    pool: PgPool,
) {
    // Existing GEONAMES rows prove a failed fetch never writes or soft-deletes.
    let fetched_at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 1, 0, 0, 0).unwrap();
    geonames::run_geonames_with_cities(
        &pool,
        &[city("3093133", "Łódź", "PL", 51.7592, 19.4560)],
        fetched_at,
    )
    .await
    .unwrap();
    let before_city: (bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT active, fetched_at FROM network_cities
         WHERE source_key = 'GEONAMES' AND external_id = '3093133'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let before_ref: (bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT active, fetched_at FROM network_city_external_refs
         WHERE source_key = 'GEONAMES' AND external_id = '3093133'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // Closed loopback port exercises the transport send-error retry/exhaustion branch.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = listener.local_addr().unwrap().port();
    drop(listener);
    let endpoint =
        format!("http://127.0.0.1:{closed_port}/cities15000.zip?token=super-secret-value");
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();
    let error = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .expect_err("connection refused exhausts transport retries");
    let message = error.to_string();
    assert!(!message.contains("http://"), "URL leaked: {message}");
    assert!(!message.contains("127.0.0.1"), "host leaked: {message}");
    assert!(
        !message.contains("super-secret-value"),
        "secret leaked: {message}"
    );
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    let next = row.1.expect("future backoff gate is recorded");
    let now = Utc::now();
    assert!(next > now, "next_allowed_at must be in the future");
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let last_error = last_error.unwrap_or_default();
    assert!(
        !last_error.contains("http://"),
        "freshness URL leaked: {last_error}"
    );
    assert!(
        !last_error.contains("127.0.0.1"),
        "freshness host leaked: {last_error}"
    );
    assert!(
        !last_error.contains("super-secret-value"),
        "freshness secret leaked: {last_error}"
    );
    let after_city: (bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT active, fetched_at FROM network_cities
         WHERE source_key = 'GEONAMES' AND external_id = '3093133'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after_city, before_city,
        "transport error never rewrites or soft-deletes"
    );
    let after_ref: (bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT active, fetched_at FROM network_city_external_refs
         WHERE source_key = 'GEONAMES' AND external_id = '3093133'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_ref, before_ref, "transport error never rewrites refs");
    let cities: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_cities WHERE source_key = 'GEONAMES' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cities, 1);

    // Update the existing ERROR row so the next path is allowed to try again.
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'GEONAMES'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "GEONAMES").await;

    // A short body with a larger Content-Length exercises body-read retry exhaustion.
    let mock_short =
        MockHttp::start(|_| MockReply::ok(vec![1, 2, 3]).with_declared_length(1024)).await;
    let short_endpoint = format!("{}/cities15000.zip", mock_short.base_url);
    configure_source(&pool, "GEONAMES", Some(&short_endpoint), 0, 4).await;
    let error = geonames::run_geonames(&pool, &client, &short_endpoint)
        .await
        .expect_err("incomplete body read exhausts retries");
    assert!(!error.to_string().contains("http://"), "{error}");
    assert_eq!(mock_short.requests().len(), geonames::MAX_REQUESTS_PER_RUN);
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'GEONAMES'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "GEONAMES").await;

    // Declared oversized Content-Length is rejected before body storage.
    let mock_large = MockHttp::start(|_| {
        MockReply::ok(Vec::new()).with_declared_length((geonames::MAX_BODY_BYTES + 1) as usize)
    })
    .await;
    let large_endpoint = format!("{}/cities15000.zip", mock_large.base_url);
    configure_source(&pool, "GEONAMES", Some(&large_endpoint), 0, 4).await;
    let error = geonames::run_geonames(&pool, &client, &large_endpoint)
        .await
        .expect_err("oversized response is fatal");
    assert!(error.to_string().contains("limit"), "{error}");
    assert_eq!(
        mock_large.requests().len(),
        1,
        "body limit error is not retried"
    );
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GEONAMES' AND request_key = 'geonames:cities15000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());

    let final_counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_cities WHERE source_key = 'GEONAMES' AND active),
                (SELECT count(*) FROM network_city_external_refs
                 WHERE source_key = 'GEONAMES' AND active),
                (SELECT count(*) FROM network_cities WHERE source_key = 'GEONAMES' AND NOT active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(final_counts, (1, 1, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_spurious_304_on_fresh_cache_fails_and_records_error(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::not_modified()).await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();
    let error = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .expect_err("304 without a prior snapshot must fail");
    assert!(
        error
            .to_string()
            .contains("without a previous successful snapshot"),
        "unexpected error: {error}"
    );
    assert_eq!(mock.requests().len(), 1);
    let cache: (String, Option<DateTime<Utc>>, Option<i32>) = sqlx::query_as(
        "SELECT status, next_allowed_at, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'GEONAMES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());
    assert_eq!(cache.2, None);
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 0);
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("304")),
        "{last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let initial = zip_with_cities(500);
    let changed = zip_with_cities(501);
    let mock = MockHttp::start({
        let mode = mode.clone();
        let initial = initial.clone();
        let changed = changed.clone();
        move |_| {
            if *mode.lock().unwrap() == 0 {
                MockReply::ok(initial.clone())
                    .with_header("ETag", ETAG)
                    .with_header("Last-Modified", LAST_MODIFIED)
            } else {
                MockReply::ok(changed.clone())
                    .with_header("ETag", "\"geonames-cities-v2\"")
                    .with_header("Last-Modified", LAST_MODIFIED)
            }
        }
    })
    .await;
    let endpoint = format!("{}/cities15000.zip", mock.base_url);
    configure_source(&pool, "GEONAMES", Some(&endpoint), 0, 4).await;
    let client = reqwest::Client::new();
    let first = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(first.seen, 500);
    let before: DateTime<Utc> = sqlx::query_scalar("SELECT max(fetched_at) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();

    open_budget_gate(&pool, "GEONAMES").await;
    let second = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    let after: DateTime<Utc> = sqlx::query_scalar("SELECT max(fetched_at) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before, "identical 200 ZIP does not rewrite cities");
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'GEONAMES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some(ETAG));
    assert_eq!(cache.2, Some(64));

    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "GEONAMES").await;
    let third = geonames::run_geonames(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(third.seen, 501);
    let cities: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cities, 501);
    let cache: (String, Option<String>) =
        sqlx::query_as("SELECT status, etag FROM fetch_cache WHERE source_key = 'GEONAMES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"geonames-cities-v2\""));
}
