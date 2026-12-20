//! EMODnet Human Activities submarine cable worker tests (unit + ignored DB/mock WFS).
//!
//! Run ignored integration tests with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!  cargo test -p worker-runtime --test emodnet_cables -- --ignored`

#![allow(clippy::type_complexity)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::emodnet_cables::{
    self, CABLE_LAYERS, EmodnetCableRoute, USER_AGENT_VALUE,
};
use worker_runtime::sources::http_cache;
use worker_runtime::{WorkerSource, run_once};

fn skipped_stats() -> worker_runtime::RunStats {
    worker_runtime::RunStats {
        skipped: true,
        ..worker_runtime::RunStats::default()
    }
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
            headers: vec![("Content-Type".into(), "application/json".into())],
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
        Self {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
        }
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
                    let mut buffer = vec![0u8; 64 * 1024];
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
            base_url: format!("http://{address}/wfs"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn header_value(request: &str, header: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(header)
            .then(|| value.trim().to_string())
    })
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

async fn configure_source(pool: &PgPool, url: &str, refresh_interval_secs: i32, daily_budget: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', bulk_source_url = $1,
             refresh_interval_secs = $2, daily_budget = $3
         WHERE key = 'EMODNET_HA'",
    )
    .bind(url)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "EMODNET_HA source row must exist");
}

async fn open_budget_gate(pool: &PgPool, source_key: &str) {
    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '1 hour',
             next_allowed_at = now() - interval '1 second'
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

async fn seed_city(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    country: &str,
    lat: f64,
    lon: f64,
) {
    sqlx::query(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location, source_key,
              external_id, active)
         VALUES ($1, $2, $3, lower($3), ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                 'GEONAMES', $6, true)",
    )
    .bind(country)
    .bind(format!("test:{external_id}"))
    .bind(name)
    .bind(lon)
    .bind(lat)
    .bind(external_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_osm_landing(pool: &PgPool, city_id: i64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_landing_points
             (source_key, external_id, name, city_id, country_code, scope, location,
              location_precision, status, active)
         VALUES ('OSM', 'osm:node/777', 'OSM Sentinel Landing', $1, 'PL', 'EUROPE',
                 ST_SetSRID(ST_MakePoint(18.6466, 54.352), 4326)::geography,
                 'EXACT_PUBLIC', 'ACTIVE', true)
         RETURNING id",
    )
    .bind(city_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn untouched_counts(pool: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_sites),
                (SELECT count(*) FROM stations),
                (SELECT count(*) FROM external_sites)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn emodnet_domain_snapshot(pool: &PgPool) -> (i64, i64, DateTime<Utc>, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_route_segments
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT max(fetched_at) FROM network_routes
                 WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_import_runs
                 WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_import_runs
                 WHERE source_key = 'EMODNET_HA' AND file_sha256 = $1)",
    )
    .bind(http_cache::sha256_hex(b""))
    .fetch_one(pool)
    .await
    .unwrap()
}

fn feature_for(layer: &str, index: usize) -> Value {
    let lon = 18.6466 + (index as f64) * 0.00001;
    let lat = 54.352 + (index as f64) * 0.00001;
    json!({
        "type": "Feature",
        "id": format!("{layer}.{index}"),
        "geometry": {
            "type": "MultiLineString",
            "coordinates": [[
                [lon, lat],
                [lon + 0.002, lat + 0.002]
            ]]
        },
        "properties": {
            "id": format!("{layer}-{index}"),
            "pipe_name": format!("Synthetic {layer} cable {index}"),
            "operator": "Synthetic Telco; secret@example.test",
            "status": if index.is_multiple_of(2) { "active" } else { "planned" },
            "fluid": "FIBRE",
            "year": 2020 + (index % 5) as i64,
            "contact_email": "secret@example.test",
            "phone": "+48000 000 111",
            "website": "https://secret.example.test/cable"
        }
    })
}

fn wfs_page(features: &[Value], start_index: usize, count: usize) -> Vec<u8> {
    let end = start_index.saturating_add(count).min(features.len());
    let page = if start_index >= features.len() {
        Vec::new()
    } else {
        features[start_index..end].to_vec()
    };
    serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "numberMatched": features.len(),
        "numberReturned": page.len(),
        "crs": {
            "type": "name",
            "properties": { "name": "urn:ogc:def:crs:EPSG::4326" }
        },
        "features": page
    }))
    .unwrap()
}

struct MockState {
    layer_counts: BTreeMap<&'static str, usize>,
    fail_layer: Option<&'static str>,
    fail_page: Option<(&'static str, usize)>,
    empty_layer: Option<&'static str>,
    always_200: bool,
    always_200_layer: Option<&'static str>,
}

impl MockState {
    fn normal(bsh_count: usize) -> Self {
        let mut layer_counts = BTreeMap::new();
        for layer in CABLE_LAYERS {
            layer_counts.insert(layer.layer, 1);
        }
        layer_counts.insert("bshcontiscables", bsh_count);
        Self {
            layer_counts,
            fail_layer: None,
            fail_page: None,
            empty_layer: None,
            always_200: false,
            always_200_layer: None,
        }
    }
}

fn handler(state: Arc<Mutex<MockState>>) -> impl Fn(&str) -> MockReply + Send + Sync + 'static {
    move |request| {
        let Some(type_name) = query_param(request, "typeNames") else {
            return MockReply::status("400 Bad Request");
        };
        let layer = type_name
            .strip_prefix("emodnet:")
            .unwrap_or(type_name.as_str())
            .to_string();
        let start_index = query_param(request, "startIndex")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        let count = query_param(request, "count")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(100);
        let state = state.lock().unwrap();
        if state.fail_layer == Some(layer.as_str()) {
            return MockReply::status("500 Internal Server Error");
        }
        if state.fail_page == Some((layer.as_str(), start_index)) {
            return MockReply::status("500 Internal Server Error");
        }
        let features = if state.empty_layer == Some(layer.as_str()) {
            Vec::new()
        } else {
            let count = state.layer_counts.get(layer.as_str()).copied().unwrap_or(0);
            (0..count).map(|index| feature_for(&layer, index)).collect()
        };
        let version = if state.empty_layer == Some(layer.as_str()) {
            "empty".to_string()
        } else {
            state
                .layer_counts
                .get(layer.as_str())
                .copied()
                .unwrap_or(0)
                .to_string()
        };
        let etag = format!("\"{layer}-v{version}\"");
        let conditional_etag = header_value(request, "If-None-Match");
        if !state.always_200
            && state.always_200_layer != Some(layer.as_str())
            && conditional_etag.as_deref() == Some(etag.as_str())
        {
            return MockReply::not_modified();
        }
        let body = wfs_page(&features, start_index, count);
        MockReply::ok(body)
            .with_header("ETag", &etag)
            .with_header("Last-Modified", "Tue, 01 Dec 2026 00:00:00 GMT")
    }
}

async fn seed_pair_and_landing(pool: &PgPool) -> i64 {
    seed_city(
        pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    seed_city(
        pool,
        "test-rostock",
        "Synthetic Rostock",
        "DE",
        54.0924,
        12.0991,
    )
    .await;
    let gdansk_id: i64 =
        sqlx::query_scalar("SELECT id FROM network_cities WHERE external_id = 'test-gdansk'")
            .fetch_one(pool)
            .await
            .unwrap();
    insert_osm_landing(pool, gdansk_id).await
}

fn synthetic_feature_body() -> Value {
    json!({
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "id": "R1",
                "geometry": {
                    "type": "MultiLineString",
                    "coordinates": [[[18.6466, 54.352], [12.0991, 54.0924]]]
                },
                "properties": {
                    "id": "R1",
                    "name": "Synthetic Cable U",
                    "operator": "Good Co; bad@example.test; +48000 123",
                    "status": "ACTIVE",
                    "fluid": "FIBRE",
                    "year": 2023,
                    "contact_email": "secret@example.test",
                    "phone": "+48000 999",
                    "website": "https://secret.example.test"
                }
            },
            {
                "type": "Feature",
                "id": "R2",
                "geometry": {
                    "type": "MultiLineString",
                    "coordinates": [[[18.6466, 54.352], [18.66, 54.36]]]
                },
                "properties": {
                    "id": "R2",
                    "pipe_name": "Second Synthetic Cable",
                    "operator": "Another Co",
                    "status": "4",
                    "fluid": "FIBRE",
                    "contact_email": "secret@example.test"
                }
            }
        ]
    })
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_gate_disabled_pending_rejected_returns_skipped_without_http_or_writes(
    pool: PgPool,
) {
    let state = Arc::new(Mutex::new(MockState::normal(1)));
    let mock = MockHttp::start(handler(state)).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();
    let routes = CABLE_LAYERS[0];
    let manual_layer = [(
        routes,
        vec![EmodnetCableRoute {
            external_id: "emodnet:bshcontiscables:GATE".to_string(),
            name: "Gate Cable".to_string(),
            status: "ACTIVE".to_string(),
            owners: vec![],
            length_km: 1.0,
            segments: vec![vec![(18.6466, 54.352), (18.66, 54.36)]],
        }],
    )];

    for (enabled, status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        sqlx::query(
            "UPDATE source_catalog SET enabled = $1, license_status = $2 WHERE key = 'EMODNET_HA'",
        )
        .bind(enabled)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
        let stats = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
            .await
            .unwrap();
        assert_eq!(stats, skipped_stats());
        let outcome: anyhow::Result<Option<worker_runtime::RunStats>> = Ok(Some(stats));
        assert_eq!(
            WorkerSource::EmodnetCables.wait_after(&outcome).as_secs(),
            3_600,
            "gate skip retries hourly"
        );
        let stats = emodnet_cables::run_emodnet_cables_with_layers(&pool, &manual_layer)
            .await
            .unwrap();
        assert_eq!(stats, skipped_stats());
    }
    assert!(mock.requests().is_empty());
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_route_segments WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_import_runs WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM fetch_budget WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0, 0, 0));

    // Recorded consent opens the approved+enabled gate.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = true,
             consent_reference = 'TEST-CONSENT', consent_date = current_date
         WHERE key = 'EMODNET_HA'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let accepted = emodnet_cables::run_emodnet_cables_with_layers(&pool, &manual_layer)
        .await
        .unwrap();
    assert_eq!(accepted.seen, 1);
    assert!(!accepted.skipped);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_with_layers_upserts_routes_segments_audit_and_soft_deletes(pool: PgPool) {
    let landing_id = seed_pair_and_landing(&pool).await;
    let untouched_before = untouched_counts(&pool).await;

    let bsh_layer = CABLE_LAYERS[0];
    let bsh_routes =
        emodnet_cables::parse_layer(bsh_layer.layer, &synthetic_feature_body()).unwrap();
    assert_eq!(bsh_routes.len(), 2);
    let cica_layer = CABLE_LAYERS[1];
    let cica_fixture: Value =
        serde_json::from_str(include_str!("fixtures/emodnet_cables/cicacables.geojson")).unwrap();
    let cica_routes = emodnet_cables::parse_layer(cica_layer.layer, &cica_fixture).unwrap();

    let stats = emodnet_cables::run_emodnet_cables_with_layers(
        &pool,
        &[(bsh_layer, bsh_routes.clone()), (cica_layer, cica_routes)],
    )
    .await
    .unwrap();
    assert_eq!(stats.seen, 3);
    assert_eq!(stats.changed, 3);

    let route_rows: Vec<(
        String,
        String,
        String,
        String,
        bool,
        Vec<String>,
        Option<f64>,
        Option<f64>,
        Option<i16>,
        Option<i16>,
        Option<i16>,
        String,
        bool,
    )> = sqlx::query_as(
        "SELECT external_id, name, normalized_name, status, cross_border, owners,
                length_km::float8, capacity_gbps::float8, fiber_pairs, rfs_year,
                NULL::smallint, confidence, active
         FROM network_routes WHERE source_key = 'EMODNET_HA' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(route_rows.len(), 3);
    let r1 = route_rows
        .iter()
        .find(|row| row.0 == "emodnet:bshcontiscables:R1")
        .unwrap();
    assert_eq!(r1.1, "Synthetic Cable U");
    assert_eq!(r1.2, "synthetic cable u");
    assert_eq!(r1.3, "ACTIVE");
    assert!(r1.4, "PL->DE cable is cross-border");
    assert_eq!(r1.5, vec!["Good Co".to_string()]);
    assert!(r1.6.unwrap() > 0.0);
    assert_eq!(r1.7, None);
    assert_eq!(r1.8, None);
    assert_eq!(r1.9, None, "public with_layers carries no parse metadata");
    assert_eq!(r1.11, "MEDIUM");
    assert!(r1.12);
    let r2 = route_rows
        .iter()
        .find(|row| row.0 == "emodnet:bshcontiscables:R2")
        .unwrap();
    assert_eq!(r2.3, "UNKNOWN");
    assert!(!r2.4);
    assert_eq!(r2.9, None);
    let cica = route_rows
        .iter()
        .find(|row| row.0 == "emodnet:cicacables:ES-CICA-010")
        .unwrap();
    assert!(!cica.4);
    assert_eq!(cica.3, "ACTIVE");

    let segments: Vec<(
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
        String,
        bool,
        String,
        i32,
        String,
        bool,
    )> = sqlx::query_as(
        "SELECT s.external_id, s.from_city_id, s.to_city_id, s.from_landing_id,
                s.to_landing_id, s.from_country_code::text, s.to_country_code::text,
                s.geometry_kind, s.is_approximate, ST_GeometryType(s.geom), ST_SRID(s.geom),
                s.confidence, s.active
         FROM network_route_segments s
         WHERE s.source_key = 'EMODNET_HA' ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(segments.len(), 2, "unmatched CICA segment is skipped");
    let seg1 = &segments[0];
    assert_eq!(seg1.0, "emodnet:bshcontiscables:R1:0");
    assert!(seg1.1.is_some() && seg1.2.is_some());
    assert_eq!(seg1.3, Some(landing_id));
    assert_eq!(seg1.4, None);
    assert_eq!(seg1.5.as_deref(), Some("PL"));
    assert_eq!(seg1.6.as_deref(), Some("DE"));
    assert_eq!(seg1.7, "SOURCE_GEOMETRY");
    assert!(!seg1.8);
    assert_eq!(seg1.9, "ST_LineString");
    assert_eq!(seg1.10, 4326);
    assert_eq!(seg1.11, "MEDIUM");
    assert!(seg1.12);

    let import: (String, String, String, String, Value, String) = sqlx::query_as(
        "SELECT import_kind, dataset_name, status, dataset_version, record_counts, file_sha256
         FROM network_import_runs WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(import.0, "ROUTES");
    assert_eq!(import.1, "emodnet-ha-cables");
    assert_eq!(import.2, "SUCCEEDED");
    assert!(!import.3.is_empty());
    assert_eq!(import.4["routes"], 3);
    assert_eq!(import.4["segments"], 2);
    assert_eq!(import.5.len(), 64);
    let refreshed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(refreshed.is_some());
    let route_landings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_route_landings WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(route_landings, 0);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    let no_bad_values: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(array_to_string(owners, ' '), ' '), '') ||
                coalesce((SELECT string_agg(name, ' ') FROM network_routes
                          WHERE source_key = 'EMODNET_HA'), '')
         FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!no_bad_values.contains("secret@example.test"));
    assert!(!no_bad_values.contains("bad@example.test"));
    assert!(!no_bad_values.contains("+48000"));

    let second_routes = vec![bsh_routes[0].clone()];
    emodnet_cables::run_emodnet_cables_with_layers(&pool, &[(bsh_layer, second_routes)])
        .await
        .unwrap();
    let active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes
         WHERE source_key = 'EMODNET_HA' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        active,
        vec![
            ("emodnet:bshcontiscables:R1".to_string(), true),
            ("emodnet:bshcontiscables:R2".to_string(), false),
            ("emodnet:cicacables:ES-CICA-010".to_string(), true),
        ]
    );
    let segment_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_route_segments
         WHERE source_key = 'EMODNET_HA' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        segment_active,
        vec![
            ("emodnet:bshcontiscables:R1:0".to_string(), true),
            ("emodnet:bshcontiscables:R2:0".to_string(), false),
        ]
    );
    let runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(runs, 2);
    let latest_counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latest_counts["routes"], 2);
    assert_eq!(latest_counts["segments"], 1);
    let osm_landing_active: bool =
        sqlx::query_scalar("SELECT active FROM network_landing_points WHERE id = $1")
            .bind(landing_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(osm_landing_active);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_http_paginates_per_layer_page_keys_conditional_304_hash_skip_and_budget(
    pool: PgPool,
) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let state = Arc::new(Mutex::new(MockState::normal(101)));
    let mock = MockHttp::start(handler(state.clone())).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();

    let first = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(first.seen, 106);
    assert_eq!(first.changed, 106);
    let requests = mock.requests();
    assert_eq!(
        requests.len(),
        7,
        "bsh has 2 pages plus 5 single-page layers"
    );
    for request in &requests {
        assert_eq!(
            header_value(request, "User-Agent").as_deref(),
            Some(USER_AGENT_VALUE)
        );
        assert!(request.starts_with("GET /wfs?"));
    }
    let bsh_requests: Vec<&String> = requests
        .iter()
        .filter(|request| {
            query_param(request, "typeNames").as_deref() == Some("emodnet:bshcontiscables")
        })
        .collect();
    assert_eq!(bsh_requests.len(), 2);
    assert_eq!(
        query_param(bsh_requests[0], "count").as_deref(),
        Some("100")
    );
    let starts: Vec<String> = bsh_requests
        .iter()
        .map(|request| query_param(request, "startIndex").unwrap())
        .collect();
    assert_eq!(starts, vec!["0".to_string(), "100".to_string()]);
    assert_eq!(
        query_param(bsh_requests[0], "srsName").as_deref(),
        Some("EPSG:4326")
    );
    assert_eq!(
        query_param(bsh_requests[0], "outputFormat").as_deref(),
        Some("application/json")
    );

    let cache_keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'EMODNET_HA' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut expected_keys = vec![
        "emodnet_ha_cables:bshcontiscables:page:0".to_string(),
        "emodnet_ha_cables:bshcontiscables:page:100".to_string(),
    ];
    for layer in &CABLE_LAYERS[1..] {
        expected_keys.push(format!("emodnet_ha_cables:{}:page:0", layer.layer));
    }
    expected_keys.sort();
    assert_eq!(cache_keys, expected_keys);
    let cache_state: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        cache_state
            .iter()
            .all(|(status, sha)| status == "OK"
                && sha.as_ref().is_some_and(|value| value.len() == 64))
    );
    let cache_dump: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(request_key || ' ' || coalesce(etag, '') || ' ' ||
                coalesce(last_modified, '') || ' ' || coalesce(content_sha256, '') ||
                ' ' || status, '|'), '')
         FROM fetch_cache WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for forbidden in [
        "secret",
        "http://",
        "FeatureCollection",
        "Synthetic",
        "contact_email",
    ] {
        assert!(!cache_dump.contains(forbidden), "cache leaked {forbidden}");
    }
    let route_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes WHERE source_key = 'EMODNET_HA' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(route_count, 106);
    let segment_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_route_segments WHERE source_key = 'EMODNET_HA' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(segment_count, 106);
    let rfs_year: Option<i16> = sqlx::query_scalar(
        "SELECT rfs_year FROM network_routes
         WHERE source_key = 'EMODNET_HA'
           AND external_id = 'emodnet:bshcontiscables:bshcontiscables-0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        rfs_year,
        Some(2020),
        "per-parse year metadata populates rfs_year"
    );
    let import: (String, Value, String) = sqlx::query_as(
        "SELECT status, record_counts, file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(import.0, "SUCCEEDED");
    assert_eq!(import.1["routes"], 106);
    assert_eq!(import.1["segments"], 106);
    assert_eq!(import.2.len(), 64);
    let full_sha = import.2;
    let used_today: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HA'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        used_today, 1,
        "one run-level reservation covers all layers/pages"
    );
    let fetched_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // Conditional 304 on every layer/page skips parse/upsert and never prunes.
    open_budget_gate(&pool, "EMODNET_HA").await;
    let second = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(second.changed, 0);
    assert_eq!(second.seen, 106);
    let after_second = mock.requests();
    assert_eq!(after_second.len(), 14);
    for request in &after_second[7..] {
        assert!(
            header_value(request, "If-None-Match").is_some(),
            "conditional header expected after first success"
        );
    }
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'EMODNET_HA' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(statuses.iter().all(|status| status == "NOT_MODIFIED"));
    let fetched_after_304: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fetched_after_304, fetched_before);
    let sha_304: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        sha_304, full_sha,
        "all-304 digest must equal full 200 digest"
    );

    // Identical 200 bodies (server ignores validators) also skip rewrite.
    state.lock().unwrap().always_200 = true;
    open_budget_gate(&pool, "EMODNET_HA").await;
    let third = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(third.changed, 0);
    assert_eq!(mock.requests().len(), 21);
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'EMODNET_HA' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(statuses.iter().all(|status| status == "OK"));
    let fetched_after_hash_skip: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        fetched_after_hash_skip, fetched_before,
        "hash skip never rewrites or prunes"
    );
    let sha_hash_skip: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        sha_hash_skip, full_sha,
        "200 hash-skip digest must equal full digest"
    );

    // Mixed cache state: one layer returns 200 hash-skip, the rest 304.
    {
        let mut locked = state.lock().unwrap();
        locked.always_200 = false;
        locked.always_200_layer = Some("cicacables");
    }
    open_budget_gate(&pool, "EMODNET_HA").await;
    let mixed = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(mixed.changed, 0);
    assert_eq!(mock.requests().len(), 28);
    let sha_mixed: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        sha_mixed, full_sha,
        "mixed 304/200-hash-skip digest must equal full digest"
    );
    let active_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes WHERE source_key = 'EMODNET_HA' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_after, 106);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_304_without_prior_content_hash_fails_closed_and_preserves_rows(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let state = Arc::new(Mutex::new(MockState::normal(101)));
    let mock = MockHttp::start(handler(state)).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();

    let first = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(first.seen, 106);
    assert_eq!(first.changed, 106);
    let full_sha: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let snapshot_before = emodnet_domain_snapshot(&pool).await;
    assert_eq!(snapshot_before.0, 106);
    assert_eq!(snapshot_before.1, 106);
    assert_eq!(snapshot_before.3, 1);
    assert_eq!(
        snapshot_before.4, 0,
        "initial run must succeed without an empty-content audit hash"
    );
    let page0_before: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let page100_before: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(page0_before.0, "OK");
    assert!(page0_before.1.is_some());
    assert_eq!(page100_before.0, "OK");
    assert!(page100_before.1.is_some());

    // Probe page (>0) has validators/ETag but no prior content hash.
    sqlx::query(
        "UPDATE fetch_cache SET content_sha256 = NULL
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .execute(&pool)
    .await
    .unwrap();
    open_budget_gate(&pool, "EMODNET_HA").await;
    let error = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .expect_err("304 without prior content hash on probe page must fail");
    let message = error.to_string();
    assert!(
        message.contains("partial sync") && message.contains("bshcontiscables"),
        "{message}"
    );
    assert!(
        message.contains("304 without a previous successful snapshot"),
        "{message}"
    );
    assert!(
        !message.contains("http://") && !message.contains("127.0.0.1"),
        "URL leaked: {message}"
    );
    let page100_failed: (String, Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, content_sha256, next_allowed_at FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(page100_failed.0, "ERROR");
    assert_eq!(page100_failed.1, None);
    assert!(page100_failed.2.is_some_and(|next| next > Utc::now()));
    let page0_after_probe_failure: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        page0_after_probe_failure, page0_before,
        "failed run must not commit deferred 304 cache status"
    );
    let not_modified_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'EMODNET_HA' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified_rows, 0);
    assert_eq!(
        emodnet_domain_snapshot(&pool).await,
        snapshot_before,
        "failed run must preserve prior rows and write no audit"
    );
    let latest_sha: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latest_sha, full_sha);

    // Restore the probe page, then drop the content hash from page 0 itself.
    sqlx::query(
        "UPDATE fetch_cache
         SET status = 'OK', next_allowed_at = NULL, content_sha256 = $1
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .bind(page100_before.1.as_deref())
    .execute(&pool)
    .await
    .unwrap();
    open_budget_gate(&pool, "EMODNET_HA").await;
    sqlx::query(
        "UPDATE fetch_cache SET content_sha256 = NULL
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .expect_err("304 without prior content hash on page 0 must fail");
    let message = error.to_string();
    assert!(
        message.contains("partial sync") && message.contains("bshcontiscables"),
        "{message}"
    );
    assert!(
        message.contains("304 without a previous successful snapshot"),
        "{message}"
    );
    assert!(
        !message.contains("http://") && !message.contains("127.0.0.1"),
        "URL leaked: {message}"
    );
    let page0_failed: (String, Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, content_sha256, next_allowed_at FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(page0_failed.0, "ERROR");
    assert_eq!(page0_failed.1, None);
    assert!(page0_failed.2.is_some_and(|next| next > Utc::now()));
    let page100_after_page0_failure: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        page100_after_page0_failure, page100_before,
        "failed run must not commit deferred 304 cache status"
    );
    let not_modified_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'EMODNET_HA' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified_rows, 0);
    assert_eq!(
        emodnet_domain_snapshot(&pool).await,
        snapshot_before,
        "failed run must preserve prior rows and write no audit"
    );
    let latest_sha: String = sqlx::query_scalar(
        "SELECT file_sha256 FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latest_sha, full_sha);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_304_without_prior_cache_rows_fails_closed_without_writes(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let mock = MockHttp::start(|_: &str| MockReply::not_modified()).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();

    let error = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .expect_err("304 without any prior cache row must fail");
    let message = error.to_string();
    assert!(
        message.contains("partial sync")
            && message.contains("304 without a previous successful snapshot"),
        "{message}"
    );
    assert!(
        !message.contains("http://") && !message.contains("127.0.0.1"),
        "URL leaked: {message}"
    );
    assert_eq!(mock.requests().len(), 6);
    let failed_page: (String, Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, content_sha256, next_allowed_at FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(failed_page.0, "ERROR");
    assert_eq!(failed_page.1, None);
    assert!(failed_page.2.is_some_and(|next| next > Utc::now()));
    let errors: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'EMODNET_HA' AND status = 'ERROR'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(errors, 6);
    let not_modified_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'EMODNET_HA' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified_rows, 0);
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_route_segments WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_import_runs WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_partial_layer_failure_is_atomic_and_recovery_prunes_stale_rows(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let state = Arc::new(Mutex::new(MockState::normal(2)));
    let mock = MockHttp::start(handler(state.clone())).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();
    let first = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(first.seen, 7);
    assert_eq!(first.changed, 7);
    let fetched_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let runs_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let cache_before: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let requests_before = mock.requests().len();

    {
        let mut locked = state.lock().unwrap();
        locked.fail_layer = Some("cicacables");
        locked.empty_layer = Some("bshcontiscables");
    }
    open_budget_gate(&pool, "EMODNET_HA").await;
    let error = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .expect_err("partial layer failure fails the run");
    let message = error.to_string();
    assert!(
        message.contains("partial sync") && message.contains("cicacables"),
        "{message}"
    );
    assert!(
        !message.contains("http://") && !message.contains("127.0.0.1"),
        "URL leaked: {message}"
    );
    let new_requests = mock.requests().len() - requests_before;
    assert!(
        new_requests >= 3,
        "cicacables retries consume attempts: {new_requests}"
    );
    let cached: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:cicacables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cached.0, "ERROR");
    assert!(cached.1.is_some_and(|next| next > Utc::now()));
    let cache_after_failure: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache_after_failure, cache_before,
        "failed run must not commit deferred success/hash metadata"
    );
    let after_failure: (i64, i64, DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_route_segments
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT max(fetched_at) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_import_runs
                 WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after_failure.0, 7,
        "no domain rows written on partial failure"
    );
    assert_eq!(after_failure.1, 7);
    assert_eq!(after_failure.2, fetched_before);
    assert_eq!(
        after_failure.3, runs_before,
        "no SUCCEEDED audit on failure"
    );
    let stale_still_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_routes
         WHERE source_key = 'EMODNET_HA'
           AND external_id = 'emodnet:bshcontiscables:bshcontiscables-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stale_still_active);

    // Recovery: the same changed layer now has one route; because the failed
    // run never advanced cache success, recovery refetches, upserts, and prunes.
    {
        let mut locked = state.lock().unwrap();
        locked.fail_layer = None;
        locked.empty_layer = None;
        locked.layer_counts.insert("bshcontiscables", 1);
    }
    open_budget_gate(&pool, "EMODNET_HA").await;
    let recovered = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(recovered.seen, 6);
    assert_eq!(recovered.changed, 1);
    let bsh_rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes
         WHERE source_key = 'EMODNET_HA'
           AND external_id LIKE 'emodnet:bshcontiscables:%'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        bsh_rows,
        vec![
            (
                "emodnet:bshcontiscables:bshcontiscables-0".to_string(),
                true
            ),
            (
                "emodnet:bshcontiscables:bshcontiscables-1".to_string(),
                false
            ),
        ]
    );
    let stale_segment_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_route_segments
         WHERE source_key = 'EMODNET_HA'
           AND external_id = 'emodnet:bshcontiscables:bshcontiscables-1:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!stale_segment_active);
    let after_recovery: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_route_segments
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_import_runs
                 WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_recovery, (6, 6, runs_before + 1));
    let cache_recovered: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_recovered.0, "OK");
    assert_ne!(cache_recovered.1, cache_before.1);
    let latest_counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'EMODNET_HA' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latest_counts["routes"], 6);
    assert_eq!(latest_counts["segments"], 6);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_page_failure_records_error_on_page_key_and_recovery_prunes(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let state = Arc::new(Mutex::new(MockState::normal(101)));
    let mock = MockHttp::start(handler(state.clone())).await;
    configure_source(&pool, &mock.base_url, 0, 10).await;
    let client = reqwest::Client::new();
    let first = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(first.seen, 106);
    let fetched_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_routes WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let cache_before: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    state.lock().unwrap().fail_page = Some(("bshcontiscables", 100));
    open_budget_gate(&pool, "EMODNET_HA").await;
    let error = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .expect_err("page 2 failure fails the run");
    let message = error.to_string();
    assert!(
        message.contains("partial sync") && message.contains("bshcontiscables"),
        "{message}"
    );
    let failed_page: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:100'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(failed_page.0, "ERROR");
    assert!(failed_page.1.is_some_and(|next| next > Utc::now()));
    let cache_after: (String, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256 FROM fetch_cache
         WHERE source_key = 'EMODNET_HA'
           AND request_key = 'emodnet_ha_cables:bshcontiscables:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_after, cache_before);
    let after_failure: (i64, i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT count(*) FROM network_route_segments
                 WHERE source_key = 'EMODNET_HA' AND active),
                (SELECT max(fetched_at) FROM network_routes
                 WHERE source_key = 'EMODNET_HA' AND active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_failure, (106, 106, fetched_before));

    {
        let mut locked = state.lock().unwrap();
        locked.fail_page = None;
        locked.layer_counts.insert("bshcontiscables", 1);
    }
    open_budget_gate(&pool, "EMODNET_HA").await;
    let recovered = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(recovered.seen, 6);
    let active_bsh: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes
         WHERE source_key = 'EMODNET_HA' AND active
           AND external_id LIKE 'emodnet:bshcontiscables:%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_bsh, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn emodnet_budget_cap_production_interval_and_worker_run(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let state = Arc::new(Mutex::new(MockState::normal(1)));
    let mock = MockHttp::start(handler(state)).await;
    let client = reqwest::Client::new();

    configure_source(&pool, &mock.base_url, 3_600, 0).await;
    let blocked = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(blocked, skipped_stats());
    let blocked_outcome: anyhow::Result<Option<worker_runtime::RunStats>> = Ok(Some(blocked));
    assert_eq!(
        WorkerSource::EmodnetCables
            .wait_after(&blocked_outcome)
            .as_secs(),
        3_600,
        "budget skip retries hourly"
    );
    assert!(mock.requests().is_empty());
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_routes WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'EMODNET_HA'),
                (SELECT count(*) FROM network_import_runs WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));

    use sqlx::Executor;
    pool.execute("DELETE FROM fetch_budget WHERE source_key = 'EMODNET_HA'")
        .await
        .unwrap();
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(1);
    http_cache::acquire_request_slot(
        &cap,
        &pool,
        "EMODNET_HA",
        "emodnet_ha_cables:bshcontiscables:page:0",
        now,
    )
    .await
    .unwrap();
    let cap_error = http_cache::acquire_request_slot(
        &cap,
        &pool,
        "EMODNET_HA",
        "emodnet_ha_cables:bshcontiscables:page:0",
        now,
    )
    .await
    .expect_err("second request exceeds cap");
    assert!(http_cache::is_request_cap_exceeded(&cap_error).is_some());
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'EMODNET_HA'")
        .execute(&pool)
        .await
        .unwrap();
    const {
        assert!(emodnet_cables::MAX_REQUESTS_PER_RUN == 360);
    }

    configure_source(&pool, &mock.base_url, 3_600, 50).await;
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::EmodnetCables)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 6);
    assert_eq!(mock.requests().len(), 6);
    let heartbeat: (String, i64) = sqlx::query_as(
        "SELECT status, items_seen FROM worker_heartbeats
         WHERE worker = 'emodnet-ha-cables'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, ("OK".to_string(), 6));
    let worker_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM worker_runs WHERE worker = 'emodnet-ha-cables' AND status = 'OK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(worker_runs, 1);
    let used: (i64, Option<i64>) = sqlx::query_as(
        "SELECT used_today, daily_limit FROM fetch_budget WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, (1, Some(50)));

    let immediate = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(immediate, skipped_stats());
    assert_eq!(mock.requests().len(), 6, "hourly budget gate blocks HTTP");

    open_budget_gate(&pool, "EMODNET_HA").await;
    let again = emodnet_cables::run_emodnet_cables(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(again.changed, 0, "same bodies skip rewrite");
    assert_eq!(mock.requests().len(), 12);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HA'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 2, "one run-level reservation per run");
}
