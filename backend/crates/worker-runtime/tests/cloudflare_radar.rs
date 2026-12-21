//! Cloudflare Radar parser, worker, cache, and offline-contract tests.
//!
//! Run ignored database/mock tests with:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test cloudflare_radar -- --ignored --test-threads=1`

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::cloudflare_radar::{
    API_TOKEN_ENV, CACHE_KEY_HTTP_TIMESERIES, CACHE_KEY_OUTAGES, CACHE_KEY_QUALITY_IQI,
    DATASET_NAME, DATASET_VERSION, DEFAULT_ENDPOINT, HTTP_TIMESERIES_PATH, MAX_BODY_BYTES,
    MAX_REQUESTS_PER_RUN, OUTAGES_PATH, QUALITY_IQI_PATH, REQUEST_TIMEOUT, RadarEndpoint, SOURCE,
    USER_AGENT_VALUE, WORKER, parse_http_timeseries_body, parse_outages_body, parse_quality_body,
    run_cloudflare_radar, snapshot_sha256,
};
use worker_runtime::sources::http_cache;
use worker_runtime::{RunStats, WorkerSource, run_once};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/radar")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockReply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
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

fn request_target(request: &str) -> String {
    request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_string()
}

fn request_header(request: &str, header: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(header)
            .then(|| value.trim().to_string())
    })
}

fn endpoint_of(request: &str) -> RadarEndpoint {
    let path = request_target(request);
    if path.contains("/annotations/outages") {
        RadarEndpoint::Outages
    } else if path.contains("/quality/iqi/summary") {
        RadarEndpoint::QualityIqi
    } else if path.contains("/http/timeseries") {
        RadarEndpoint::HttpTimeseries
    } else {
        panic!("unexpected Radar request target: {path}");
    }
}

fn body_for(endpoint: RadarEndpoint) -> Vec<u8> {
    match endpoint {
        RadarEndpoint::Outages => fixture("outages.json"),
        RadarEndpoint::QualityIqi => fixture("quality.json"),
        RadarEndpoint::HttpTimeseries => fixture("http_timeseries.json"),
    }
}

async fn configure_source(
    pool: &PgPool,
    url: Option<&str>,
    refresh_interval_secs: i32,
    daily_budget: i32,
) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false,
             bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = $3
         WHERE key = 'CLOUDFLARE_RADAR'",
    )
    .bind(url)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "CLOUDFLARE_RADAR seed must exist");
}

async fn relax_budget(pool: &PgPool) {
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_outage_events" => "SELECT count(*) FROM network_outage_events",
        "network_network_metrics" => "SELECT count(*) FROM network_network_metrics",
        "network_outage_events_active" => "SELECT count(*) FROM network_outage_events WHERE active",
        "network_network_metrics_active" => {
            "SELECT count(*) FROM network_network_metrics WHERE active"
        }
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "network_routes" => "SELECT count(*) FROM network_routes",
        "network_country_bandwidth" => "SELECT count(*) FROM network_country_bandwidth",
        "network_performance_samples" => "SELECT count(*) FROM network_performance_samples",
        "network_ixp_traffic_samples" => "SELECT count(*) FROM network_ixp_traffic_samples",
        "network_ixps" => "SELECT count(*) FROM network_ixps",
        "fetch_cache" => "SELECT count(*) FROM fetch_cache",
        "fetch_budget" => "SELECT count(*) FROM fetch_budget",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn untouched_counts(pool: &PgPool) -> [i64; 7] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "network_routes").await,
        count(pool, "network_country_bandwidth").await,
        count(pool, "network_performance_samples").await,
        count(pool, "network_ixp_traffic_samples").await,
        count(pool, "network_ixps").await,
    ]
}

async fn seed_reference_rows(pool: &PgPool) -> (i64, i64, i64) {
    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location, source_key,
              external_id, fetched_at, active)
         VALUES ('PL', 'geonames:756135', 'Warszawa', rf_unaccent(lower('Warszawa')),
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 'GEONAMES', 'geonames:warszawa', now(), true)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps
             (source_key, external_id, name, city_id, city_name, country_code,
              location, location_precision, status, active)
         VALUES ('PCH_IXP_DIRECTORY', 'ix:pl-waw', 'PCH IXP Warszawa', $1, 'Warszawa',
                 'PL', NULL, 'CITY', 'ACTIVE', true)
         RETURNING id",
    )
    .bind(city_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let asn_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns
             (asn, name, normalized_name, country_code, source_key, fetched_at, active)
         VALUES (64500, 'Synthetic AS64500', rf_unaccent(lower('Synthetic AS64500')),
                 'DE', 'ROUTEVIEWS', now(), true)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (city_id, ixp_id, asn_id)
}

#[test]
fn contract_constants_keys_urls_and_worker_registration_match() {
    assert_eq!(SOURCE, "CLOUDFLARE_RADAR");
    assert_eq!(WORKER, "cloudflare-radar");
    assert_eq!(
        DEFAULT_ENDPOINT,
        "https://api.cloudflare.com/client/v4/radar"
    );
    assert_eq!(USER_AGENT_VALUE, "rf-platform-radar/0.1");
    assert_eq!(API_TOKEN_ENV, "CLOUDFLARE_RADAR_API_TOKEN");
    assert_eq!(MAX_BODY_BYTES, 4 * 1024 * 1024);
    assert_eq!(REQUEST_TIMEOUT, std::time::Duration::from_secs(30));
    assert_eq!(MAX_REQUESTS_PER_RUN, 9);
    assert_eq!(DATASET_NAME, "cloudflare-radar-7d");
    assert_eq!(DATASET_VERSION, "7d");
    assert_eq!(CACHE_KEY_OUTAGES, "cloudflare_radar:outages");
    assert_eq!(CACHE_KEY_QUALITY_IQI, "cloudflare_radar:quality_iqi");
    assert_eq!(
        CACHE_KEY_HTTP_TIMESERIES,
        "cloudflare_radar:http_timeseries"
    );
    assert_eq!(
        OUTAGES_PATH,
        "/annotations/outages?format=json&dateRange=7d&limit=100"
    );
    assert_eq!(
        QUALITY_IQI_PATH,
        "/quality/iqi/summary?format=json&dateRange=7d"
    );
    assert_eq!(
        HTTP_TIMESERIES_PATH,
        "/http/timeseries?format=json&dateRange=7d&aggInterval=1d"
    );
    assert_eq!(
        RadarEndpoint::Outages.url("http://127.0.0.1:9/"),
        format!("http://127.0.0.1:9{OUTAGES_PATH}")
    );
    assert_eq!(
        RadarEndpoint::QualityIqi.url("https://example.invalid/radar"),
        format!("https://example.invalid/radar{QUALITY_IQI_PATH}")
    );

    assert_eq!(
        WorkerSource::CloudflareRadar.worker_name(),
        "cloudflare-radar"
    );
    assert_eq!(
        WorkerSource::CloudflareRadar.source_key(),
        "CLOUDFLARE_RADAR"
    );
    assert_eq!(
        WorkerSource::CloudflareRadar.interval(),
        std::time::Duration::from_secs(86_400)
    );
    assert_eq!(
        WorkerSource::CloudflareRadar.retry_interval(),
        std::time::Duration::from_secs(3_600)
    );
}

#[test]
fn parses_outage_fixture_sanitizes_html_and_ignores_unknown_fields() {
    let outages = parse_outages_body(&fixture("outages.json")).expect("outage fixture");
    assert_eq!(outages.len(), 3);
    let pl = &outages[0];
    assert_eq!(pl.external_id, "cf:outage:pl");
    assert_eq!(pl.title, "Major outage & disruption in Poland");
    assert_eq!(pl.scope, "COUNTRY");
    assert_eq!(pl.country_code.as_deref(), Some("PL"));
    assert_eq!(pl.asn, None);
    assert_eq!(pl.city_code.as_deref(), Some("geonames:756135"));
    assert_eq!(pl.ixp_code.as_deref(), Some("ix:pl-waw"));
    assert_eq!(pl.severity.as_deref(), Some("HIGH"));
    assert_eq!(pl.ended_at, None);
    assert_eq!(
        pl.source_url.as_deref(),
        Some("https://radar.cloudflare.com/outages/cf-outage-pl")
    );
    let asn = &outages[1];
    assert_eq!(asn.external_id, "cf:outage:asn");
    assert_eq!(asn.title, "Synthetic ASN outage");
    assert_eq!(asn.scope, "ASN");
    assert_eq!(asn.asn, Some(64500));
    assert_eq!(asn.country_code.as_deref(), Some("DE"));
    assert!(asn.started_at.is_some() && asn.ended_at.is_some());
    let debug = format!("{outages:?}");
    assert!(!debug.contains("not-stored"), "{debug}");
    assert!(!debug.contains("ignored_extra"), "{debug}");
}

#[test]
fn sanitizes_outage_text_truncates_and_rejects_contacts_or_invalid_rows() {
    let payload = json!({
        "success": true,
        "errors": [],
        "result": {
            "annotations": [{
                "id": "cf:outage:html",
                "title": "<script>alert(1)</script><b>Bold</b> &amp; <i>plain</i>\n text",
                "description": "<em>desc</em>",
                "scope": "COUNTRY",
                "country_code": "pl",
                "detected_at": "2026-12-18T10:05:00Z"
            }]
        }
    });
    let parsed = parse_outages_body(&serde_json::to_vec(&payload).unwrap()).unwrap();
    assert_eq!(parsed[0].title, "Bold & plain text");
    assert_eq!(parsed[0].country_code.as_deref(), Some("PL"));

    let long_title = format!("<b>{}</b>", "A".repeat(400));
    let payload = json!({
        "result": {"annotations": [{
            "id": "cf:outage:long",
            "title": long_title,
            "scope": "COUNTRY",
            "country_code": "PL",
            "detected_at": "2026-12-18T10:05:00Z"
        }]}
    });
    let parsed = parse_outages_body(&serde_json::to_vec(&payload).unwrap()).unwrap();
    assert_eq!(parsed[0].title.chars().count(), 300);

    for (label, annotation) in [
        (
            "email title",
            json!({"id":"x","title":"contact ops@example.invalid","scope":"COUNTRY",
                   "country_code":"PL","detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "email description",
            json!({"id":"x","title":"Outage","description":"mail ops@example.invalid",
                   "scope":"COUNTRY","country_code":"PL","detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "missing title",
            json!({"id":"x","scope":"COUNTRY","country_code":"PL",
                   "detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "empty id",
            json!({"id":"","title":"Outage","scope":"COUNTRY","country_code":"PL",
                   "detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "bad scope",
            json!({"id":"x","title":"Outage","scope":"CITY","country_code":"PL",
                   "detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "COUNTRY with asn",
            json!({"id":"x","title":"Outage","scope":"COUNTRY","country_code":"PL",
                   "asn":64500,"detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "ASN without asn",
            json!({"id":"x","title":"Outage","scope":"ASN",
                   "detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "inverted dates",
            json!({"id":"x","title":"Outage","scope":"ASN","asn":64500,
                   "started_at":"2026-12-18T12:00:00Z","ended_at":"2026-12-18T11:00:00Z",
                   "detected_at":"2026-12-18T10:05:00Z"}),
        ),
        (
            "unsafe source url",
            json!({"id":"x","title":"Outage","scope":"COUNTRY","country_code":"PL",
                   "detected_at":"2026-12-18T10:05:00Z",
                   "source_url":"https://user:pass@example.invalid/outage"}),
        ),
    ] {
        let payload = json!({"result": {"annotations": [annotation]}});
        let error = parse_outages_body(&serde_json::to_vec(&payload).unwrap()).expect_err(label);
        let message = error.to_string();
        assert!(
            !message.contains("ops@example.invalid"),
            "{label}: {message}"
        );
        assert!(!message.contains("user:pass"), "{label}: {message}");
    }

    let error = parse_outages_body(b"not json SECRET_BODY_TOKEN").expect_err("malformed json");
    assert!(!error.to_string().contains("SECRET_BODY_TOKEN"));
    let payload = json!({"success": false, "errors": [{"message": "denied"}], "result": {}});
    assert!(
        parse_outages_body(&serde_json::to_vec(&payload).unwrap())
            .expect_err("unsuccessful envelope")
            .to_string()
            .contains("unsuccessful")
    );
}

#[test]
fn parses_quality_and_timeseries_fixtures_and_validates_metric_rules() {
    let quality = parse_quality_body(&fixture("quality.json")).expect("quality fixture");
    assert_eq!(quality.len(), 4);
    assert_eq!(quality[0].scope, "COUNTRY");
    assert_eq!(quality[0].entity_code, "PL");
    assert_eq!(quality[0].metric, "QUALITY_INDEX");
    assert_eq!(quality[0].value, 3.4);
    assert_eq!(quality[0].unit, "score");
    assert_eq!(quality[1].metric, "LATENCY_MS");
    assert_eq!(quality[1].unit, "ms");
    assert_eq!(quality[3].scope, "ASN");
    assert_eq!(quality[3].entity_code, "64500");
    assert!(quality[0].period_end > quality[0].period_start);

    let timeseries =
        parse_http_timeseries_body(&fixture("http_timeseries.json")).expect("timeseries fixture");
    assert_eq!(timeseries.len(), 4);
    assert_eq!(timeseries[0].metric, "TRAFFIC_INDEX");
    assert_eq!(timeseries[0].value, 1.42);
    assert_eq!(timeseries[1].entity_code, "DE");

    for (label, body) in [
        (
            "negative value",
            json!({"result":{"summary":[{"scope":"COUNTRY","entity_code":"PL",
                "metric":"QUALITY_INDEX","period_start":"2026-12-18T00:00:00Z",
                "period_end":"2026-12-19T00:00:00Z","value":-1,"unit":"score"}]}}),
        ),
        (
            "inverted period",
            json!({"result":{"summary":[{"scope":"COUNTRY","entity_code":"PL",
                "metric":"QUALITY_INDEX","period_start":"2026-12-19T00:00:00Z",
                "period_end":"2026-12-18T00:00:00Z","value":1,"unit":"score"}]}}),
        ),
        (
            "equal period",
            json!({"result":{"summary":[{"scope":"COUNTRY","entity_code":"PL",
                "metric":"QUALITY_INDEX","period_start":"2026-12-18T00:00:00Z",
                "period_end":"2026-12-18T00:00:00Z","value":1,"unit":"score"}]}}),
        ),
        (
            "unknown metric",
            json!({"result":{"summary":[{"scope":"COUNTRY","entity_code":"PL",
                "metric":"BOGUS","period_start":"2026-12-18T00:00:00Z",
                "period_end":"2026-12-19T00:00:00Z","value":1,"unit":"score"}]}}),
        ),
        (
            "invalid scope",
            json!({"result":{"summary":[{"scope":"CITY","entity_code":"PL",
                "metric":"QUALITY_INDEX","period_start":"2026-12-18T00:00:00Z",
                "period_end":"2026-12-19T00:00:00Z","value":1,"unit":"score"}]}}),
        ),
        (
            "bad asn",
            json!({"result":{"summary":[{"scope":"ASN","entity_code":"0",
                "metric":"QUALITY_INDEX","period_start":"2026-12-18T00:00:00Z",
                "period_end":"2026-12-19T00:00:00Z","value":1,"unit":"score"}]}}),
        ),
    ] {
        assert!(
            parse_quality_body(&serde_json::to_vec(&body).unwrap()).is_err(),
            "{label}"
        );
    }
    let metrics_not_quality = json!({"result":{"summary":[{
        "scope":"COUNTRY","entity_code":"PL","metric":"TRAFFIC_INDEX",
        "period_start":"2026-12-18T00:00:00Z","period_end":"2026-12-19T00:00:00Z",
        "value":1,"unit":"index"
    }]}});
    assert!(parse_quality_body(&serde_json::to_vec(&metrics_not_quality).unwrap()).is_err());
    let quality_metric_not_timeseries = json!({"result":{"series":[{
        "scope":"COUNTRY","entity_code":"PL","metric":"QUALITY_INDEX",
        "period_start":"2026-12-18T00:00:00Z","period_end":"2026-12-19T00:00:00Z",
        "value":1,"unit":"score"
    }]}});
    assert!(
        parse_http_timeseries_body(&serde_json::to_vec(&quality_metric_not_timeseries).unwrap())
            .is_err()
    );
}

#[test]
fn snapshot_hash_is_deterministic_and_endpoint_separated() {
    let outages = fixture("outages.json");
    let quality = fixture("quality.json");
    let first = snapshot_sha256(&[
        (RadarEndpoint::Outages, outages.as_slice()),
        (RadarEndpoint::QualityIqi, quality.as_slice()),
    ]);
    let second = snapshot_sha256(&[
        (RadarEndpoint::Outages, outages.as_slice()),
        (RadarEndpoint::QualityIqi, quality.as_slice()),
    ]);
    assert_eq!(first, second);
    assert_eq!(first.len(), 64);
    let swapped = snapshot_sha256(&[
        (RadarEndpoint::QualityIqi, quality.as_slice()),
        (RadarEndpoint::Outages, outages.as_slice()),
    ]);
    assert_ne!(first, swapped);
    let different = snapshot_sha256(&[(RadarEndpoint::Outages, quality.as_slice())]);
    assert_ne!(first, different);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_disabled_pending_and_missing_token_make_zero_http_and_zero_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::status("500 Internal Server Error")).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let skipped = RunStats {
        skipped: true,
        ..RunStats::default()
    };

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect("disabled gate returns skipped");
    assert_eq!(stats, skipped);
    assert!(mock.requests().is_empty());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    assert_eq!(count(&pool, "fetch_cache").await, 0);
    assert_eq!(count(&pool, "fetch_budget").await, 0);

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'CLOUDFLARE_RADAR'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect("pending gate returns skipped");
    assert_eq!(stats, skipped);
    assert!(mock.requests().is_empty());
    assert!(!http_cache::source_gate_open(&pool, "IODA").await.unwrap());
    assert!(
        !http_cache::source_gate_open(&pool, "IXP_TRAFFIC_OPTIONAL")
            .await
            .unwrap()
    );
    assert!(
        !http_cache::source_gate_open(&pool, "CLOUDFLARE_RADAR")
            .await
            .unwrap()
    );

    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    for empty in ["", "   \t\n"] {
        let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, empty)
            .await
            .expect("missing token returns skipped");
        assert_eq!(stats, skipped);
    }
    assert!(mock.requests().is_empty());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    assert_eq!(count(&pool, "fetch_cache").await, 0);
    assert_eq!(count(&pool, "fetch_budget").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_200_upserts_maps_allowed_entities_records_cache_and_audits(pool: PgPool) {
    let (city_id, ixp_id, asn_id) = seed_reference_rows(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let mock = MockHttp::start(|request| {
        let endpoint = endpoint_of(request);
        MockReply::ok(body_for(endpoint))
            .with_header("ETag", &format!("\"{endpoint:?}-v1\""))
            .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect("radar run");
    assert_eq!(stats.seen, 8);
    assert_eq!(stats.changed, 8);
    assert!(!stats.skipped);

    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(request_target(&requests[0]), OUTAGES_PATH);
    assert_eq!(request_target(&requests[1]), QUALITY_IQI_PATH);
    assert_eq!(request_target(&requests[2]), HTTP_TIMESERIES_PATH);
    for request in &requests {
        assert_eq!(
            request_header(request, "Authorization").as_deref(),
            Some(format!("Bearer {token}").as_str()),
            "Authorization bearer token must be sent"
        );
        assert_eq!(
            request_header(request, "User-Agent").as_deref(),
            Some(USER_AGENT_VALUE)
        );
    }

    type OutageRow = (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
        DateTime<Utc>,
        Option<String>,
        bool,
    );
    let outages: Vec<OutageRow> = sqlx::query_as(
        "SELECT external_id, title, scope, country_code::text, severity,
                asn, city_id, ixp_id, NULL::text,
                started_at, ended_at, detected_at, source_url, active
         FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR'
         ORDER BY external_id DESC",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(outages.len(), 2, "US out-of-scope outage is skipped");
    let pl = &outages[0];
    assert_eq!(pl.0, "cf:outage:pl");
    assert_eq!(pl.1, "Major outage & disruption in Poland");
    assert_eq!(pl.2, "COUNTRY");
    assert_eq!(pl.3, "PL");
    assert_eq!(pl.4.as_deref(), Some("HIGH"));
    assert_eq!(pl.5, None);
    assert_eq!(pl.6, Some(city_id));
    assert_eq!(pl.7, Some(ixp_id));
    assert!(pl.8.is_none());
    assert!(pl.9.is_some() && pl.10.is_none());
    assert_eq!(
        pl.12.as_deref(),
        Some("https://radar.cloudflare.com/outages/cf-outage-pl")
    );
    assert!(pl.13);
    let asn = &outages[1];
    assert_eq!(asn.0, "cf:outage:asn");
    assert_eq!(asn.1, "Synthetic ASN outage");
    assert_eq!(asn.2, "ASN");
    assert_eq!(asn.3, "DE");
    assert_eq!(asn.5, Some(64500));
    assert_eq!(asn.6, None);
    assert_eq!(asn.7, None);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM network_outage_events WHERE country_code = 'US'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
    let _ = asn_id;

    type MetricRow = (String, String, String, String, f64, String, bool);
    let metrics: Vec<MetricRow> = sqlx::query_as(
        "SELECT scope, entity_code, metric, period_start::text,
                value::float8, unit, active
         FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR'
         ORDER BY metric, entity_code",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(metrics.len(), 6);
    assert_eq!(metrics[0].0, "COUNTRY");
    assert_eq!(metrics[0].1, "DE");
    assert_eq!(metrics[0].2, "LATENCY_MS");
    assert_eq!(metrics[0].3, "2026-12-18 00:00:00+00");
    assert_eq!(metrics[0].4, 22.5);
    assert_eq!(metrics[0].5, "ms");
    assert!(metrics.iter().all(|row| row.6));
    assert_eq!(
        metrics
            .iter()
            .filter(|row| row.2 == "QUALITY_INDEX")
            .count(),
        2
    );
    assert_eq!(
        metrics
            .iter()
            .filter(|row| row.2 == "TRAFFIC_INDEX")
            .count(),
        3
    );
    assert!(
        metrics
            .iter()
            .all(|row| row.0 != "COUNTRY" || row.1 != "US"),
        "out-of-scope country metrics are filtered"
    );
    assert_eq!(
        metrics
            .iter()
            .find(|row| row.0 == "ASN" && row.2 == "QUALITY_INDEX")
            .expect("ASN metric")
            .1,
        "64500"
    );

    let outages_body = fixture("outages.json");
    let quality_body = fixture("quality.json");
    let timeseries_body = fixture("http_timeseries.json");
    let expected_sha = snapshot_sha256(&[
        (RadarEndpoint::Outages, outages_body.as_slice()),
        (RadarEndpoint::QualityIqi, quality_body.as_slice()),
        (RadarEndpoint::HttpTimeseries, timeseries_body.as_slice()),
    ]);
    let audit: (
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT import_kind, dataset_name, dataset_version, file_sha256::text,
                record_counts, status, error
         FROM network_import_runs WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "METRICS");
    assert_eq!(audit.1, DATASET_NAME);
    assert_eq!(audit.2.as_deref(), Some(DATASET_VERSION));
    assert_eq!(audit.3.as_deref(), Some(expected_sha.as_str()));
    assert_eq!(audit.4, json!({"outage_events": 2, "metric_points": 6}));
    assert_eq!(audit.5, "SUCCEEDED");
    assert_eq!(audit.6, None);

    type CacheRow = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<DateTime<Utc>>,
    );
    let cache: Vec<CacheRow> = sqlx::query_as(
        "SELECT request_key, status, etag, last_modified, content_sha256, next_allowed_at
         FROM fetch_cache WHERE source_key = 'CLOUDFLARE_RADAR'
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
        vec![
            CACHE_KEY_HTTP_TIMESERIES,
            CACHE_KEY_OUTAGES,
            CACHE_KEY_QUALITY_IQI
        ]
    );
    for row in &cache {
        assert_eq!(row.1, "OK");
        assert!(row.2.as_deref().is_some_and(|value| value.contains("-v1")));
        assert_eq!(row.3.as_deref(), Some("Thu, 18 Dec 2026 00:00:00 GMT"));
        assert_eq!(row.4.as_deref().map(str::len), Some(64));
        assert_eq!(row.5, None);
    }
    let outages_sha = cache
        .iter()
        .find(|row| row.0 == CACHE_KEY_OUTAGES)
        .and_then(|row| row.4.clone())
        .unwrap();
    assert_eq!(outages_sha, sha256_hex(&outages_body));
    let text: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(concat_ws('|', request_key, etag, last_modified,
                content_sha256, status), ';'), '')
         FROM fetch_cache WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for forbidden in [
        token,
        "http://",
        "https://",
        "/annotations/outages",
        "Major outage",
        "format=json",
    ] {
        assert!(
            !text.contains(forbidden),
            "fetch_cache leaked {forbidden:?}: {text}"
        );
    }
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'fetch_cache'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        columns
            .iter()
            .all(|column| !column.to_ascii_lowercase().contains("body")),
        "fetch_cache stores no response body: {columns:?}"
    );

    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        used, 1,
        "one run-level reservation covers all three endpoints"
    );
    let fresh: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh.is_some());
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_304_and_unchanged_200_preserve_rows_and_refresh_freshness(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let endpoint = endpoint_of(request);
            let etag = format!("\"{endpoint:?}-v1\"");
            if *mode.lock().unwrap() >= 1
                && request_header(request, "If-None-Match").as_deref() == Some(etag.as_str())
                && request_header(request, "If-Modified-Since").is_some()
            {
                return MockReply::not_modified();
            }
            MockReply::ok(body_for(endpoint))
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let first = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    assert_eq!(first.changed, 8);
    let domain_before: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT max(fetched_at) FROM network_outage_events),
                (SELECT max(fetched_at) FROM network_network_metrics)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let fresh_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    *mode.lock().unwrap() = 1;
    relax_budget(&pool).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    assert_eq!(second, RunStats::default());
    let requests = mock.requests();
    assert_eq!(requests.len(), 6);
    for request in &requests[3..] {
        assert!(
            request_header(request, "If-None-Match").is_some(),
            "{request}"
        );
        assert!(
            request_header(request, "If-Modified-Since").is_some(),
            "{request}"
        );
        assert_eq!(
            request_header(request, "Authorization").as_deref(),
            Some(format!("Bearer {token}").as_str())
        );
    }
    let cache: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(cache.iter().all(|row| row.1 == "NOT_MODIFIED"));
    assert!(
        cache
            .iter()
            .all(|row| row.2.as_deref().is_some_and(|etag| etag.contains("-v1")))
    );
    assert!(
        cache
            .iter()
            .all(|row| row.3.as_deref().map(str::len) == Some(64))
    );
    let domain_after: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT max(fetched_at) FROM network_outage_events),
                (SELECT max(fetched_at) FROM network_network_metrics)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(domain_after, domain_before, "all 304 preserves domain rows");
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    let fresh_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh_after > fresh_before, "304 refreshes freshness");

    // A 200 with an identical body but a new ETag is unchanged content:
    // record NOT_MODIFIED, skip parse/upsert/audit, preserve prior ETag.
    let mode2 = Arc::new(Mutex::new(0_u8));
    let mock2 = MockHttp::start({
        let mode2 = mode2.clone();
        move |request| {
            let endpoint = endpoint_of(request);
            let etag = if *mode2.lock().unwrap() == 0 {
                format!("\"{endpoint:?}-v1\"")
            } else {
                format!("\"{endpoint:?}-v2\"")
            };
            MockReply::ok(body_for(endpoint))
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, Some(&mock2.base_url), 3600, 12).await;
    relax_budget(&pool).await;
    let stats = run_cloudflare_radar(&pool, &client, &mock2.base_url, token)
        .await
        .unwrap();
    assert_eq!(stats, RunStats::default());
    let cache_after: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(cache_after.iter().all(|row| row.1 == "NOT_MODIFIED"));
    assert!(
        cache_after
            .iter()
            .all(|row| row.2.as_deref().is_some_and(|etag| etag.contains("-v1")))
    );
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    let domain_after_unchanged: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT max(fetched_at) FROM network_outage_events),
                (SELECT max(fetched_at) FROM network_network_metrics)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(domain_after_unchanged, domain_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_mixed_304_preserves_unchanged_endpoint_and_soft_deletes_changed_domain(
    pool: PgPool,
) {
    let mode = Arc::new(Mutex::new(0_u8));
    let changed_quality = Arc::new(Mutex::new(fixture("quality.json")));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let changed_quality = changed_quality.clone();
        move |request| {
            let endpoint = endpoint_of(request);
            let etag = format!("\"{endpoint:?}-v1\"");
            if *mode.lock().unwrap() >= 1 {
                match endpoint {
                    RadarEndpoint::QualityIqi => {
                        return MockReply::ok(changed_quality.lock().unwrap().clone())
                            .with_header("ETag", "\"QualityIqi-v2\"");
                    }
                    RadarEndpoint::Outages | RadarEndpoint::HttpTimeseries => {
                        if request_header(request, "If-None-Match").as_deref()
                            == Some(etag.as_str())
                        {
                            return MockReply::not_modified();
                        }
                    }
                }
            }
            MockReply::ok(body_for(endpoint)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    let outage_before: (DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT max(fetched_at), count(*) FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let timeseries_before: (DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT max(fetched_at), count(*) FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND metric = 'TRAFFIC_INDEX' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_outage_events
             (source_key, external_id, title, scope, country_code, detected_at, fetched_at, active)
         VALUES ('CLOUDFLARE_RADAR', 'cf:old:outage', 'Old outage', 'COUNTRY', 'PL',
                 now() - interval '2 days', now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_network_metrics
             (source_key, scope, entity_code, metric, period_start, period_end, value, unit,
              fetched_at, active)
         VALUES
             ('CLOUDFLARE_RADAR', 'COUNTRY', 'PL', 'LATENCY_MS',
              '2026-12-10T00:00:00Z', '2026-12-11T00:00:00Z', 99, 'ms',
              now() - interval '1 day', true),
             ('CLOUDFLARE_RADAR', 'COUNTRY', 'PL', 'TRAFFIC_INDEX',
              '2026-12-10T00:00:00Z', '2026-12-11T00:00:00Z', 99, 'index',
              now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut value: Value = serde_json::from_slice(&fixture("quality.json")).unwrap();
    value["result"]["summary"][0]["value"] = json!(4.75);
    *changed_quality.lock().unwrap() = serde_json::to_vec(&value).unwrap();
    *mode.lock().unwrap() = 1;
    relax_budget(&pool).await;
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    assert_eq!(stats.changed, 3, "only quality metrics are rewritten");

    let outage_after: (DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT max(fetched_at), count(*) FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        outage_after,
        (outage_before.0, outage_before.1 + 1),
        "304 outages preserve existing rows and skip parse/upsert/soft-delete"
    );
    let old_outage_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' AND external_id = 'cf:old:outage'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        old_outage_active,
        "unchanged outage endpoint is not soft-deleted"
    );

    let timeseries_after: (DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT max(fetched_at), count(*) FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND metric = 'TRAFFIC_INDEX' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        timeseries_after,
        (timeseries_before.0, timeseries_before.1 + 1),
        "304 timeseries preserves old active rows"
    );
    let updated_quality: (f64, DateTime<Utc>) = sqlx::query_as(
        "SELECT value::float8, fetched_at FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND scope = 'COUNTRY'
           AND entity_code = 'PL' AND metric = 'QUALITY_INDEX'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(updated_quality.0, 4.75);
    let old_quality_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND metric = 'LATENCY_MS'
           AND period_start = '2026-12-10T00:00:00Z'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !old_quality_active,
        "changed quality endpoint soft-deletes old quality rows"
    );
    let old_traffic_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND metric = 'TRAFFIC_INDEX'
           AND period_start = '2026-12-10T00:00:00Z'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        old_traffic_active,
        "unchanged timeseries endpoint keeps old traffic rows active"
    );
    let cache: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![
            (
                CACHE_KEY_HTTP_TIMESERIES.to_string(),
                "NOT_MODIFIED".to_string()
            ),
            (CACHE_KEY_OUTAGES.to_string(), "NOT_MODIFIED".to_string()),
            (CACHE_KEY_QUALITY_IQI.to_string(), "OK".to_string()),
        ]
    );
    let last_hash: String = sqlx::query_scalar(
        "SELECT file_sha256::text FROM network_import_runs
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        last_hash,
        snapshot_sha256(&[(
            RadarEndpoint::QualityIqi,
            changed_quality.lock().unwrap().as_slice()
        )])
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_error_endpoint_records_redacted_error_and_preserves_prior_rows(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let endpoint = endpoint_of(request);
            if *mode.lock().unwrap() >= 1 {
                if endpoint == RadarEndpoint::QualityIqi {
                    return MockReply::status("500 Internal Server Error");
                }
                if endpoint == RadarEndpoint::Outages {
                    let mut value: Value =
                        serde_json::from_slice(&fixture("outages.json")).unwrap();
                    value["result"]["annotations"][0]["title"] = json!("Changed title");
                    return MockReply::ok(serde_json::to_vec(&value).unwrap())
                        .with_header("ETag", "\"Outages-v2\"");
                }
            }
            let etag = format!("\"{endpoint:?}-v1\"");
            MockReply::ok(body_for(endpoint))
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    let outage_before: (String, DateTime<Utc>) = sqlx::query_as(
        "SELECT title, fetched_at FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' AND external_id = 'cf:outage:pl'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let fresh_before: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    *mode.lock().unwrap() = 1;
    relax_budget(&pool).await;
    let error = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect_err("500 on quality aborts atomically");
    let message = error.to_string();
    assert!(message.contains("500"), "{message}");
    assert!(
        !message.contains("127.0.0.1") && !message.contains("http://"),
        "{message}"
    );
    assert!(!message.contains(token), "{message}");
    assert_eq!(
        mock.requests().len(),
        7,
        "initial 3 + changed outages 1 + quality 3 attempts"
    );
    let outage_after: (String, DateTime<Utc>) = sqlx::query_as(
        "SELECT title, fetched_at FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' AND external_id = 'cf:outage:pl'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        outage_after, outage_before,
        "partial outages fetch is not committed"
    );
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    let cache: Vec<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
        vec![
            CACHE_KEY_HTTP_TIMESERIES,
            CACHE_KEY_OUTAGES,
            CACHE_KEY_QUALITY_IQI
        ]
    );
    assert_eq!(cache[0].1, "OK");
    assert_eq!(cache[1].1, "OK");
    assert_eq!(cache[2].1, "ERROR");
    assert!(cache[2].2.is_some());
    let fresh_after: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        fresh_after, fresh_before,
        "failed run does not mark source fresh"
    );
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let last_error = last_error.expect("last_error recorded");
    assert!(
        !last_error.contains("127.0.0.1")
            && !last_error.contains("http://")
            && !last_error.contains(token),
        "{last_error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_transport_failure_records_redacted_error_and_writes_nothing(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let base_url = format!("http://{address}");
    configure_source(&pool, Some(&base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let error = run_cloudflare_radar(&pool, &client, &base_url, token)
        .await
        .expect_err("closed loopback port exhausts transport retries");
    let message = error.to_string();
    assert!(
        message.contains("after 3 attempts"),
        "transport retries are bounded: {message}"
    );
    assert!(
        !message.contains("127.0.0.1")
            && !message.contains("http://")
            && !message.contains(&address.to_string())
            && !message.contains(token),
        "transport error must be redacted: {message}"
    );
    let cache: (String, Option<DateTime<Utc>>, String) = sqlx::query_as(
        "SELECT status, next_allowed_at, coalesce(content_sha256, '') FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' AND request_key = $1",
    )
    .bind(CACHE_KEY_OUTAGES)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());
    assert!(cache.2.is_empty());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    let fresh: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fresh, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_oversized_body_over_4mib_is_rejected_without_writes(pool: PgPool) {
    let oversized = vec![b' '; MAX_BODY_BYTES as usize + 1];
    let mock = MockHttp::start(move |_| MockReply::ok(oversized.clone())).await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let error = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect_err("body over MAX_BODY_BYTES must fail closed");
    let message = error.to_string();
    assert!(
        message.contains(&MAX_BODY_BYTES.to_string()) && message.contains("byte limit"),
        "error names the byte limit: {message}"
    );
    assert!(
        !message.contains("127.0.0.1") && !message.contains("http://") && !message.contains(token),
        "oversized error must be redacted: {message}"
    );
    assert_eq!(
        mock.requests().len(),
        1,
        "first endpoint abort stops the run"
    );
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' AND request_key = $1",
    )
    .bind(CACHE_KEY_OUTAGES)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_asn_outage_country_falls_back_to_asn_and_operator_rows(pool: PgPool) {
    seed_reference_rows(&pool).await;
    sqlx::query(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, asn, country_code, operator_type)
         VALUES ('ROUTEVIEWS', 'op-syn-64501', 'Synthetic Operator AS64501',
                 rf_unaccent(lower('Synthetic Operator AS64501')), 64501, 'PL', 'NETWORK')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut payload: Value = serde_json::from_slice(&fixture("outages.json")).unwrap();
    let annotations = payload["result"]["annotations"]
        .as_array_mut()
        .expect("annotations");
    annotations[1]
        .as_object_mut()
        .expect("ASN outage object")
        .remove("country_code");
    annotations.push(json!({
        "id": "cf:outage:asn-op",
        "description": "Synthetic operator-fallback ASN outage",
        "scope": "ASN",
        "asn": 64501,
        "detected_at": "2026-12-17T10:00:00Z"
    }));
    annotations.push(json!({
        "id": "cf:outage:asn-unknown",
        "description": "Synthetic unresolved ASN outage",
        "scope": "ASN",
        "asn": 64502,
        "detected_at": "2026-12-17T11:00:00Z"
    }));
    let outages_body = serde_json::to_vec(&payload).unwrap();
    let mock = MockHttp::start(move |request| {
        let endpoint = endpoint_of(request);
        let body = match endpoint {
            RadarEndpoint::Outages => outages_body.clone(),
            RadarEndpoint::QualityIqi | RadarEndpoint::HttpTimeseries => body_for(endpoint),
        };
        MockReply::ok(body).with_header("ETag", &format!("\"{endpoint:?}-v1\""))
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect("radar run with ASN country fallback");
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT external_id, country_code::text FROM network_outage_events
         WHERE source_key = 'CLOUDFLARE_RADAR' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("cf:outage:asn".to_string(), Some("DE".to_string())),
            ("cf:outage:asn-op".to_string(), Some("PL".to_string())),
            ("cf:outage:asn-unknown".to_string(), None),
            ("cf:outage:pl".to_string(), Some("PL".to_string())),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_parse_error_records_error_endpoint_and_writes_nothing(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let endpoint = endpoint_of(request);
        if endpoint == RadarEndpoint::Outages {
            MockReply::ok(br#"{"success":true,"result":{"annotations":"bad"}}"#)
        } else {
            MockReply::ok(body_for(endpoint))
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let error = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect_err("parse error aborts");
    let message = error.to_string();
    assert!(
        !message.contains("127.0.0.1") && !message.contains("http://") && !message.contains(token),
        "{message}"
    );
    assert_eq!(mock.requests().len(), 3, "all three endpoints are fetched");
    let cache: Vec<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 1);
    assert_eq!(cache[0].0, CACHE_KEY_OUTAGES);
    assert_eq!(cache[0].1, "ERROR");
    assert!(cache[0].2.is_some());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    let fresh: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fresh, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_retries_503_once_per_attempt_cap_and_429_retry_after(pool: PgPool) {
    let attempts = Arc::new(Mutex::new(std::collections::HashMap::<String, u32>::new()));
    let mock = MockHttp::start({
        let attempts = attempts.clone();
        move |request| {
            let endpoint = endpoint_of(request);
            let key = format!("{endpoint:?}");
            let mut attempts = attempts.lock().unwrap();
            let count = attempts.entry(key).or_insert(0);
            *count += 1;
            if *count < 3 {
                return MockReply::status("503 Service Unavailable");
            }
            MockReply::ok(body_for(endpoint)).with_header("ETag", &format!("\"{endpoint:?}-v1\""))
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    assert_eq!(stats.changed, 8);
    assert_eq!(mock.requests().len(), 9, "3 endpoints x 3 attempts");
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 1, "retries do not consume additional budget");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM fetch_cache
             WHERE source_key = 'CLOUDFLARE_RADAR' AND status = 'OK'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        3
    );

    assert_eq!(MAX_REQUESTS_PER_RUN, 9);
    let cap_pool = pool.clone();
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&cap_pool)
        .await
        .unwrap();
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    for _ in 0..MAX_REQUESTS_PER_RUN {
        http_cache::acquire_request_slot(&cap, &pool, SOURCE, CACHE_KEY_OUTAGES, now)
            .await
            .unwrap();
    }
    let error = http_cache::acquire_request_slot(&cap, &pool, SOURCE, CACHE_KEY_OUTAGES, now)
        .await
        .expect_err("tenth request exceeds cap");
    assert!(http_cache::is_request_cap_exceeded(&error).is_some());
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' AND request_key = $1",
    )
    .bind(CACHE_KEY_OUTAGES)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM network_import_runs WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM network_outage_events WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM network_network_metrics WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    let rate_limited = MockHttp::start(|_| {
        MockReply::status("429 Too Many Requests").with_header("Retry-After", "3600")
    })
    .await;
    let error = run_cloudflare_radar(&pool, &client, &rate_limited.base_url, token)
        .await
        .expect_err("429 aborts the run");
    let message = error.to_string();
    assert!(message.contains("429"), "{message}");
    assert!(
        !message.contains("127.0.0.1") && !message.contains("http://") && !message.contains(token),
        "{message}"
    );
    assert_eq!(
        rate_limited.requests().len(),
        1,
        "long Retry-After aborts retries"
    );
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' AND request_key = $1",
    )
    .bind(CACHE_KEY_OUTAGES)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "RATE_LIMITED");
    assert!(cache.1.is_some_and(|next| next > Utc::now()));
    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(budget_next.is_some_and(|next| next > Utc::now()));
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_budget_exhaustion_backoff_and_304_without_prior_data(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let endpoint = endpoint_of(request);
        MockReply::ok(body_for(endpoint)).with_header("ETag", &format!("\"{endpoint:?}-v1\""))
    })
    .await;
    let client = reqwest::Client::new();
    let token = "synthetic-radar-token-not-real";

    configure_source(&pool, Some(&mock.base_url), 3600, 0).await;
    let stats = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .unwrap();
    assert!(
        stats.skipped,
        "exhausted budget must be reported as skipped"
    );
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert!(mock.requests().is_empty());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    assert_eq!(count(&pool, "fetch_cache").await, 0);
    let used: Option<i64> = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(used.unwrap_or(0), 0);

    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, fetched_at, next_allowed_at, status)
         VALUES ('CLOUDFLARE_RADAR', $1, now(), now() + interval '5 minutes', 'ERROR')",
    )
    .bind(CACHE_KEY_QUALITY_IQI)
    .execute(&pool)
    .await
    .unwrap();
    let error = run_cloudflare_radar(&pool, &client, &mock.base_url, token)
        .await
        .expect_err("active cache backoff fails closed");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    assert!(mock.requests().is_empty(), "backoff sends zero HTTP");
    assert_eq!(count(&pool, "fetch_budget").await, 0);
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'CLOUDFLARE_RADAR'")
        .execute(&pool)
        .await
        .unwrap();
    let not_modified = MockHttp::start(|_| MockReply::not_modified()).await;
    let error = run_cloudflare_radar(&pool, &client, &not_modified.base_url, token)
        .await
        .expect_err("304 without prior data cannot restore rows");
    assert!(error.to_string().contains("304"), "{error}");
    assert_eq!(not_modified.requests().len(), 1);
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CLOUDFLARE_RADAR' AND request_key = $1",
    )
    .bind(CACHE_KEY_OUTAGES)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());
    assert_eq!(count(&pool, "network_outage_events").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::await_holding_lock)]
async fn worker_run_once_with_token_records_heartbeat_and_worker_run(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let endpoint = endpoint_of(request);
        MockReply::ok(body_for(endpoint)).with_header("ETag", &format!("\"{endpoint:?}-v1\""))
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 12).await;
    static ENV_LOCK: Mutex<()> = Mutex::new(());
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let previous_token = std::env::var(API_TOKEN_ENV).ok();
    let restore_token = |previous: &Option<String>| {
        // SAFETY: this ignored test is run serially with --test-threads=1 while
        // holding ENV_LOCK, and restores the process value before releasing it.
        unsafe {
            match previous {
                Some(value) => std::env::set_var(API_TOKEN_ENV, value),
                None => std::env::remove_var(API_TOKEN_ENV),
            }
        }
    };
    // SAFETY: see above.
    unsafe {
        std::env::set_var(API_TOKEN_ENV, "synthetic-env-radar-token");
    }
    let store = ManualImportStore::in_memory();
    let first_result = run_once(&pool, &store, WorkerSource::CloudflareRadar).await;
    restore_token(&previous_token);
    assert_eq!(std::env::var(API_TOKEN_ENV).ok(), previous_token);
    let first = first_result.unwrap().unwrap();
    assert_eq!(first.changed, 8);
    let (status, seen, changed, runs): (String, i64, i64, i64) = sqlx::query_as(
        "SELECT h.status, h.items_seen, h.items_changed,
                (SELECT count(*) FROM worker_runs WHERE worker = 'cloudflare-radar')
         FROM worker_heartbeats h WHERE h.worker = 'cloudflare-radar'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert_eq!(seen, 8);
    assert_eq!(changed, 8);
    assert_eq!(runs, 1);
    let recorded: (String, i64, i64) = sqlx::query_as(
        "SELECT status, items_seen, items_changed FROM worker_runs
         WHERE worker = 'cloudflare-radar' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recorded.0, "OK");
    assert_eq!(recorded.1, 8);
    assert_eq!(recorded.2, 8);
    let source_fresh: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(source_fresh.is_some());

    // Missing worker token (env removed for this call) records a SKIPPED run
    // without HTTP/writes and preserves the previous success timestamp; the
    // original environment value is restored afterwards.
    relax_budget(&pool).await;
    let requests_before = mock.requests().len();
    // SAFETY: see above.
    unsafe {
        std::env::remove_var(API_TOKEN_ENV);
    }
    let second_result = run_once(&pool, &store, WorkerSource::CloudflareRadar).await;
    restore_token(&previous_token);
    assert_eq!(std::env::var(API_TOKEN_ENV).ok(), previous_token);
    let second = second_result.unwrap().unwrap();
    assert!(second.skipped);
    assert_eq!(second.seen, 0);
    assert_eq!(second.changed, 0);
    assert_eq!(mock.requests().len(), requests_before);
    let (status, last_error, last_success): (String, Option<String>, Option<DateTime<Utc>>) =
        sqlx::query_as(
            "SELECT status, last_error, last_success_at FROM worker_heartbeats
             WHERE worker = 'cloudflare-radar'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "SKIPPED");
    assert!(last_error.is_none());
    assert!(
        last_success.is_some(),
        "a skipped run must preserve the previous success timestamp"
    );
    let runs_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM worker_runs WHERE worker = 'cloudflare-radar'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(runs_after, 2);
    let (run_status, run_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, error FROM worker_runs
         WHERE worker = 'cloudflare-radar' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run_status, "SKIPPED");
    assert!(run_error.is_none());
}
