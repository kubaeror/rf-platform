//! OSM/Overpass submarine cable worker tests (unit + ignored DB/mock HTTP).
//!
//! Run ignored integration tests with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!  cargo test -p worker-runtime --test osm_network_routes -- --ignored`

#![allow(clippy::type_complexity)]

use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::http_cache;
use worker_runtime::sources::osm_network_routes::{
    self, OsmLanding, OsmRoute, OsmSegment, USER_AGENT_VALUE,
};
use worker_runtime::{WorkerSource, run_once};

fn fixture_value() -> Value {
    serde_json::from_str(include_str!(
        "fixtures/osm_network_routes/europe_overpass.json"
    ))
    .unwrap()
}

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
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: Vec::new(),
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

fn request_line(request: &str) -> &str {
    request.lines().next().unwrap_or_default()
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
         SET last_request_at = now() - interval '1 hour',
             next_allowed_at = now() - interval '1 second'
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

async fn seed_emodnet_sentinel(pool: &PgPool, city_id: i64) -> (i64, i64, i64) {
    let landing_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points
             (source_key, external_id, name, city_id, country_code, scope, location,
              location_precision, status, active)
         VALUES ('EMODNET_HA', 'emodnet:sentinel-landing', 'Sentinel Landing', $1,
                 'PL', 'EUROPE', ST_SetSRID(ST_MakePoint(18.7, 54.4), 4326)::geography,
                 'EXACT_PUBLIC', 'ACTIVE', true)
         RETURNING id",
    )
    .bind(city_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let route_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes
             (source_key, external_id, name, normalized_name, route_type, status,
              confidence, active)
         VALUES ('EMODNET_HA', 'emodnet:sentinel-route', 'Sentinel Route', 'sentinel route',
                 'SUBMARINE_CABLE', 'ACTIVE', 'MEDIUM', true)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let segment_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_route_segments
             (route_id, source_key, external_id, from_city_id, from_landing_id,
              from_country_code, geometry_kind, is_approximate, geom, confidence, active)
         VALUES ($1, 'EMODNET_HA', 'emodnet:sentinel-route:0', $2, $3, 'PL',
                 'SOURCE_GEOMETRY', false,
                 ST_SetSRID(ST_MakeLine(ST_MakePoint(18.7, 54.4), ST_MakePoint(18.8, 54.45)), 4326),
                 'MEDIUM', true)
         RETURNING id",
    )
    .bind(route_id)
    .bind(city_id)
    .bind(landing_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (landing_id, route_id, segment_id)
}

async fn table_counts(pool: &PgPool) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM network_sites),
                (SELECT count(*) FROM stations),
                (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM network_routes),
                (SELECT count(*) FROM network_landing_points)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assert_no_secret_values(pool: &PgPool) {
    let row: (String, String, String) = sqlx::query_as(
        "SELECT coalesce(string_agg(name || ' ' || external_id, ' '), ''),
                coalesce((SELECT string_agg(array_to_string(owners, ' '), ' ')
                          FROM network_routes WHERE source_key = 'OSM'), ''),
                coalesce((SELECT string_agg(coalesce(external_id, '') || ' ' ||
                                            ST_AsText(geom), ' ')
                          FROM network_route_segments WHERE source_key = 'OSM'), '')
         FROM network_landing_points WHERE source_key = 'OSM'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let combined = format!("{} {} {}", row.0, row.1, row.2);
    for forbidden in ["secret@example.test", "+48000", "contact:email"] {
        assert!(!combined.contains(forbidden), "secret leaked: {forbidden}");
    }
}

#[test]
fn cache_key_and_query_match_contract_without_database() {
    assert_eq!(
        osm_network_routes::cache_request_key(osm_network_routes::DEFAULT_ENDPOINT),
        "osm-network-routes:overpass:europe:overpass-api-de"
    );
    assert!(osm_network_routes::OVERPASS_QUERY.contains("telecom\"=\"cable_landing_station\""));
    assert!(osm_network_routes::OVERPASS_QUERY.contains("out body geom;"));
    assert_eq!(osm_network_routes::USER_AGENT_VALUE, USER_AGENT_VALUE);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_gate_disabled_or_pending_returns_skipped_without_http_or_writes(pool: PgPool) {
    let body = serde_json::to_vec(&fixture_value()).unwrap();
    let mock = MockHttp::start(move |_| MockReply::ok(body.clone())).await;
    let endpoint = format!("{}/api/interpreter", mock.base_url);
    configure_source(&pool, "OSM", Some(&endpoint), 0, 10).await;
    let client = reqwest::Client::new();

    for (enabled, status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        sqlx::query(
            "UPDATE source_catalog SET enabled = $1, license_status = $2 WHERE key = 'OSM'",
        )
        .bind(enabled)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
        let stats = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
            .await
            .unwrap();
        assert_eq!(stats, skipped_stats());
        let outcome: anyhow::Result<Option<worker_runtime::RunStats>> = Ok(Some(stats));
        assert_eq!(
            WorkerSource::OsmNetworkRoutes
                .wait_after(&outcome)
                .as_secs(),
            3_600,
            "gate skip retries hourly"
        );
        let seeded = osm_network_routes::run_osm_network_routes_with_data(
            &pool,
            &[OsmLanding {
                external_id: "osm:node/1".to_string(),
                name: "Gate Landing".to_string(),
                lat: 54.35,
                lon: 18.65,
            }],
            &[],
            Utc::now(),
        )
        .await
        .unwrap();
        assert_eq!(seeded, skipped_stats());
    }
    assert!(mock.requests().is_empty(), "gate blocks HTTP");
    let counts = table_counts(&pool).await;
    assert_eq!(counts.0, 0);
    assert_eq!(counts.1, 0);
    assert_eq!(counts.2, 0);
    assert_eq!(counts.3, 0);
    assert_eq!(counts.4, 0);
    let cache: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, 0);
    let budget: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget, 0, "gate is checked before budget");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_with_data_upserts_matches_cities_cross_border_and_soft_deletes_only_osm(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    seed_city(
        &pool,
        "test-rostock",
        "Synthetic Rostock",
        "DE",
        54.0924,
        12.0991,
    )
    .await;
    let gdansk_id: i64 =
        sqlx::query_scalar("SELECT id FROM network_cities WHERE external_id = 'test-gdansk'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (sentinel_landing, sentinel_route, sentinel_segment) =
        seed_emodnet_sentinel(&pool, gdansk_id).await;
    let counts_before = table_counts(&pool).await;

    let fetched_at = Utc.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap();
    let landings = vec![
        OsmLanding {
            external_id: "osm:node/101".to_string(),
            name: "Synthetic Landing North".to_string(),
            lat: 54.352,
            lon: 18.6466,
        },
        OsmLanding {
            external_id: "osm:node/102".to_string(),
            name: "Synthetic Landing South".to_string(),
            lat: 54.0924,
            lon: 12.0991,
        },
        OsmLanding {
            external_id: "osm:node/103".to_string(),
            name: "Synthetic Offshore Landing".to_string(),
            lat: 0.0,
            lon: 0.0,
        },
    ];
    let coordinates = vec![(18.6466, 54.352), (12.0991, 54.0924)];
    let length_km = worker_runtime::network_geo::line_length_km(&coordinates);
    let routes = vec![
        OsmRoute {
            external_id: "osm:way/201".to_string(),
            name: "Synthetic Cross Border Cable".to_string(),
            route_type: "SUBMARINE_CABLE".to_string(),
            status: "ACTIVE".to_string(),
            owners: vec![
                "Good Telco".to_string(),
                "secret@example.test".to_string(),
                "+48000".to_string(),
            ],
            length_km: Some(length_km),
            landings: vec!["osm:node/101".to_string(), "osm:node/102".to_string()],
            segments: vec![OsmSegment {
                external_id: "osm:way/201:0".to_string(),
                coordinates: coordinates.clone(),
                from_landing: Some("osm:node/101".to_string()),
                to_landing: Some("osm:node/102".to_string()),
            }],
        },
        OsmRoute {
            external_id: "osm:way/202".to_string(),
            name: "Synthetic Unanchored Route".to_string(),
            route_type: "TERRESTRIAL_FIBER".to_string(),
            status: "PLANNED".to_string(),
            owners: vec![],
            length_km: Some(10.0),
            landings: vec![],
            segments: vec![OsmSegment {
                external_id: "osm:way/202:0".to_string(),
                coordinates: vec![(0.0, 0.0), (0.1, 0.1)],
                from_landing: None,
                to_landing: None,
            }],
        },
    ];
    let stats =
        osm_network_routes::run_osm_network_routes_with_data(&pool, &landings, &routes, fetched_at)
            .await
            .unwrap();
    assert_eq!(stats.seen, 4);

    let landing_rows: Vec<(
        String,
        Option<i64>,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        bool,
        f64,
        f64,
    )> = sqlx::query_as(
        "SELECT external_id, city_id, city_name, country_code::text, scope,
                external_country_code::text, external_country_name, location_precision,
                status, active, ST_X(location::geometry), ST_Y(location::geometry)
         FROM network_landing_points WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(landing_rows.len(), 2);
    let north = &landing_rows[0];
    assert_eq!(north.0, "osm:node/101");
    assert!(north.1.is_some());
    assert_eq!(north.2.as_deref(), Some("Synthetic Gdansk"));
    assert_eq!(north.3.as_deref(), Some("PL"));
    assert_eq!(north.4, "EUROPE");
    assert_eq!(north.5, None);
    assert_eq!(north.6, None);
    assert_eq!(north.7, "EXACT_PUBLIC");
    assert_eq!(north.8, "ACTIVE");
    assert!(north.9);
    assert!((north.10 - 18.6466).abs() < 1e-6);
    assert!((north.11 - 54.352).abs() < 1e-6);
    let south = &landing_rows[1];
    assert_eq!(south.3.as_deref(), Some("DE"));
    let unmatched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_landing_points
         WHERE source_key = 'OSM' AND external_id = 'osm:node/103'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        unmatched, 0,
        "unmatched landing is skipped, never fabricated"
    );

    let route_rows: Vec<(String, String, bool, Vec<String>, Option<f64>, String, bool)> =
        sqlx::query_as(
            "SELECT external_id, route_type, cross_border, owners, length_km::float8,
                confidence, active
         FROM network_routes WHERE source_key = 'OSM' ORDER BY external_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(route_rows.len(), 2);
    assert_eq!(route_rows[0].0, "osm:way/201");
    assert_eq!(route_rows[0].1, "SUBMARINE_CABLE");
    assert!(route_rows[0].2, "PL->DE route is cross-border");
    assert_eq!(route_rows[0].3, vec!["Good Telco".to_string()]);
    assert!(route_rows[0].4.unwrap() > 0.0);
    assert_eq!(route_rows[0].5, "MEDIUM");
    assert!(route_rows[0].6);
    assert_eq!(route_rows[1].0, "osm:way/202");
    assert!(!route_rows[1].2);

    let segment_rows: Vec<(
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
         JOIN network_routes r ON r.id = s.route_id
         WHERE s.source_key = 'OSM' AND r.source_key = 'OSM'
         ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(segment_rows.len(), 1, "unanchored segment must be skipped");
    let segment = &segment_rows[0];
    assert_eq!(segment.0, "osm:way/201:0");
    assert!(segment.1.is_some() && segment.2.is_some());
    assert!(segment.3.is_some() && segment.4.is_some());
    assert_eq!(segment.5.as_deref(), Some("PL"));
    assert_eq!(segment.6.as_deref(), Some("DE"));
    assert_eq!(segment.7, "SOURCE_GEOMETRY");
    assert!(!segment.8);
    assert_eq!(segment.9, "ST_LineString");
    assert_eq!(segment.10, 4326);
    assert_eq!(segment.11, "MEDIUM");
    assert!(segment.12);

    let route_landings: Vec<(i16, bool)> = sqlx::query_as(
        "SELECT sequence, active FROM network_route_landings
         WHERE source_key = 'OSM' ORDER BY sequence",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(route_landings, vec![(0, true), (1, true)]);
    assert_no_secret_values(&pool).await;

    let counts_after = table_counts(&pool).await;
    assert_eq!(counts_after.0, counts_before.0);
    assert_eq!(counts_after.1, counts_before.1);
    assert_eq!(counts_after.2, counts_before.2);

    let fetched_at2 = Utc.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap();
    let landings2 = vec![OsmLanding {
        external_id: "osm:node/101".to_string(),
        name: "Synthetic Landing North".to_string(),
        lat: 54.352,
        lon: 18.6466,
    }];
    let routes2 = vec![OsmRoute {
        external_id: "osm:way/203".to_string(),
        name: "Synthetic Replacement Route".to_string(),
        route_type: "TERRESTRIAL_FIBER".to_string(),
        status: "ACTIVE".to_string(),
        owners: vec!["New Telco".to_string()],
        length_km: Some(2.0),
        landings: vec!["osm:node/101".to_string()],
        segments: vec![OsmSegment {
            external_id: "osm:way/203:0".to_string(),
            coordinates: vec![(18.6466, 54.352), (18.66, 54.36)],
            from_landing: Some("osm:node/101".to_string()),
            to_landing: None,
        }],
    }];
    osm_network_routes::run_osm_network_routes_with_data(&pool, &landings2, &routes2, fetched_at2)
        .await
        .unwrap();

    let active_osm: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_osm,
        vec![
            ("osm:way/201".to_string(), false),
            ("osm:way/202".to_string(), false),
            ("osm:way/203".to_string(), true),
        ]
    );
    let active_segments: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_route_segments
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_segments,
        vec![
            ("osm:way/201:0".to_string(), false),
            ("osm:way/203:0".to_string(), true),
        ]
    );
    let active_landings: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_landing_points
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_landings,
        vec![
            ("osm:node/101".to_string(), true),
            ("osm:node/102".to_string(), false),
        ]
    );
    let sentinel_active: (bool, bool, bool) = sqlx::query_as(
        "SELECT (SELECT active FROM network_landing_points WHERE id = $1),
                (SELECT active FROM network_routes WHERE id = $2),
                (SELECT active FROM network_route_segments WHERE id = $3)",
    )
    .bind(sentinel_landing)
    .bind(sentinel_route)
    .bind(sentinel_segment)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sentinel_active, (true, true, true));
    let counts_after2 = table_counts(&pool).await;
    assert_eq!(counts_after2.0, counts_before.0);
    assert_eq!(counts_after2.1, counts_before.1);
    assert_eq!(counts_after2.2, counts_before.2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_http_post_exception_cache_hash_skip_errors_and_no_soft_delete(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let body = serde_json::to_vec(&fixture_value()).unwrap();
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let body = body.clone();
        let mode = mode.clone();
        move |_| match *mode.lock().unwrap() {
            0 | 1 => MockReply::ok(body.clone()),
            2 => MockReply::status("500 Internal Server Error"),
            _ => MockReply::ok(b"not-json".to_vec()),
        }
    })
    .await;
    let endpoint = format!("{}/api/interpreter?token=super-secret-value", mock.base_url);
    configure_source(&pool, "OSM", Some(&endpoint), 0, 10).await;
    let client = reqwest::Client::new();

    let first = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert!(first.seen > 0);
    assert_eq!(mock.requests().len(), 1);
    let request = &mock.requests()[0];
    assert!(request_line(request).starts_with("POST /api/interpreter?token=super-secret-value"));
    assert_eq!(
        request_header(request, "User-Agent").as_deref(),
        Some(USER_AGENT_VALUE)
    );
    assert_eq!(request_header(request, "If-None-Match"), None);
    assert_eq!(request_header(request, "If-Modified-Since"), None);
    assert!(request.contains("data="), "Overpass query is form posted");

    let request_key = osm_network_routes::cache_request_key(&endpoint);
    assert!(request_key.starts_with("osm-network-routes:overpass:europe:"));
    for forbidden in ["http", "?", "token", "secret", "@"] {
        assert!(!request_key.contains(forbidden), "{request_key}");
    }
    let cache: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT status, content_sha256, next_allowed_at::text
         FROM fetch_cache WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&request_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_ref().map(String::len), Some(64));
    assert_eq!(cache.2, None);
    let cache_dump: String = sqlx::query_scalar(
        "SELECT coalesce(request_key, '') || ' ' || coalesce(etag, '') || ' ' ||
                coalesce(last_modified, '') || ' ' || coalesce(content_sha256, '') ||
                ' ' || status
         FROM fetch_cache WHERE source_key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for forbidden in [
        "secret",
        "http",
        "Synthetic Landing",
        "contact:email",
        "<html",
    ] {
        assert!(!cache_dump.contains(forbidden), "cache leaked {forbidden}");
    }
    let fetched_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_routes WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let route_count_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(route_count_before > 0);

    // Identical 200 body skips parse/upsert and never sends conditionals.
    *mode.lock().unwrap() = 1;
    open_budget_gate(&pool, "OSM").await;
    let second = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    assert_eq!(mock.requests().len(), 2);
    let second_request = &mock.requests()[1];
    assert_eq!(request_header(second_request, "If-None-Match"), None);
    assert_eq!(request_header(second_request, "If-Modified-Since"), None);
    let fetched_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_routes WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(fetched_after, fetched_before);

    // HTTP 500 records an error and never writes or soft-deletes.
    *mode.lock().unwrap() = 2;
    open_budget_gate(&pool, "OSM").await;
    let error = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .expect_err("HTTP 500 exhausts attempts");
    assert!(error.to_string().contains("500"), "{error}");
    assert_eq!(
        mock.requests().len(),
        2 + osm_network_routes::MAX_REQUESTS_PER_RUN
    );
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&request_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some_and(|next| next > Utc::now()));
    let after_500: (i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(*), max(fetched_at) FROM network_routes
         WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_500, (route_count_before, fetched_before));

    // Parse failure also records an error and preserves the previous snapshot.
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "OSM").await;
    *mode.lock().unwrap() = 3;
    let error = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .expect_err("invalid JSON is rejected");
    assert!(error.to_string().to_lowercase().contains("json"), "{error}");
    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&request_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    let after_parse: (i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(*), max(fetched_at) FROM network_routes
         WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_parse, (route_count_before, fetched_before));

    // Transport failure with a closed port is recorded URL-free.
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    open_budget_gate(&pool, "OSM").await;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = listener.local_addr().unwrap().port();
    drop(listener);
    let closed = format!("http://127.0.0.1:{closed_port}/api/interpreter?token=super-secret-value");
    let error = osm_network_routes::run_osm_network_routes(&pool, &client, &closed)
        .await
        .expect_err("connection refused exhausts transport retries");
    let message = error.to_string();
    assert!(
        !message.contains("http://") && !message.contains("127.0.0.1"),
        "{message}"
    );
    assert!(!message.contains("super-secret-value"), "{message}");
    let closed_key = osm_network_routes::cache_request_key(&closed);
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&closed_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some());
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let last_error = last_error.unwrap_or_default();
    assert!(!last_error.contains("http://") && !last_error.contains("127.0.0.1"));
    assert!(!last_error.contains("super-secret-value"));
    let after_transport: (i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(*), max(fetched_at) FROM network_routes
         WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_transport, (route_count_before, fetched_before));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_304_records_not_modified_without_rewrite_or_soft_delete(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let body = serde_json::to_vec(&fixture_value()).unwrap();
    let mode = Arc::new(Mutex::new(false));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |_| {
            if *mode.lock().unwrap() {
                MockReply::status("304 Not Modified")
            } else {
                MockReply::ok(body.clone())
            }
        }
    })
    .await;
    let endpoint = format!("{}/api/interpreter", mock.base_url);
    configure_source(&pool, "OSM", Some(&endpoint), 0, 10).await;
    let client = reqwest::Client::new();
    let first = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert!(first.seen > 0);
    let fetched_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_routes WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let active_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = true;
    open_budget_gate(&pool, "OSM").await;
    let second = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(second, worker_runtime::RunStats::default());
    assert_eq!(mock.requests().len(), 2);
    let key = osm_network_routes::cache_request_key(&endpoint);
    let cache: (String, Option<i32>) = sqlx::query_as(
        "SELECT status, length(content_sha256)::int FROM fetch_cache
         WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, ("NOT_MODIFIED".to_string(), Some(64)));
    let fetched_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_routes WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(fetched_after, fetched_before);
    let active_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_routes WHERE source_key = 'OSM' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_after, active_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_budget_exhaustion_request_cap_and_production_interval(pool: PgPool) {
    let body = serde_json::to_vec(&fixture_value()).unwrap();
    let mock = MockHttp::start(move |_| MockReply::ok(body.clone())).await;
    let endpoint = format!("{}/api/interpreter", mock.base_url);
    let client = reqwest::Client::new();

    configure_source(&pool, "OSM", Some(&endpoint), 3_600, 0).await;
    let blocked = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(blocked, skipped_stats());
    assert!(mock.requests().is_empty());
    let routes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_routes WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(routes, 0);
    let cache: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, 0);

    // Explicit cap: every attempt consumes a slot; one extra is refused/recorded.
    configure_source(&pool, "OSM", Some(&endpoint), 0, 5).await;
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(osm_network_routes::MAX_REQUESTS_PER_RUN);
    for _ in 0..osm_network_routes::MAX_REQUESTS_PER_RUN {
        http_cache::acquire_request_slot(
            &cap,
            &pool,
            "OSM",
            &osm_network_routes::cache_request_key(&endpoint),
            now,
        )
        .await
        .unwrap();
    }
    let cap_error = http_cache::acquire_request_slot(
        &cap,
        &pool,
        "OSM",
        &osm_network_routes::cache_request_key(&endpoint),
        now,
    )
    .await
    .expect_err("extra request exceeds the per-run cap");
    assert!(http_cache::is_request_cap_exceeded(&cap_error).is_some());
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();

    // Production-like hourly budget: one reservation per run, second run waits.
    configure_source(&pool, "OSM", Some(&endpoint), 3_600, 5).await;
    let first = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert!(first.seen > 0);
    assert_eq!(mock.requests().len(), 1);
    let second = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(second, skipped_stats());
    let skipped_outcome: anyhow::Result<Option<worker_runtime::RunStats>> = Ok(Some(second));
    assert_eq!(
        WorkerSource::OsmNetworkRoutes
            .wait_after(&skipped_outcome)
            .as_secs(),
        3_600,
        "budget skip retries hourly"
    );
    assert_eq!(mock.requests().len(), 1, "budget gate blocks HTTP");
    let used_before: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used_before, 1, "one run-level reservation");
    open_budget_gate(&pool, "OSM").await;
    let third = osm_network_routes::run_osm_network_routes(&pool, &client, &endpoint)
        .await
        .unwrap();
    assert_eq!(
        third,
        worker_runtime::RunStats::default(),
        "same content hash skips rewrite"
    );
    assert_eq!(mock.requests().len(), 2);
    let used_after: (i64, Option<i64>) =
        sqlx::query_as("SELECT used_today, daily_limit FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used_after, (2, Some(5)));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_worker_source_run_once_records_heartbeat_and_worker_run(pool: PgPool) {
    seed_city(
        &pool,
        "test-gdansk",
        "Synthetic Gdansk",
        "PL",
        54.352,
        18.6466,
    )
    .await;
    let body = serde_json::to_vec(&fixture_value()).unwrap();
    let mock = MockHttp::start(move |_| MockReply::ok(body.clone())).await;
    let endpoint = format!("{}/api/interpreter", mock.base_url);
    configure_source(&pool, "OSM", Some(&endpoint), 0, 10).await;
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::OsmNetworkRoutes)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.seen > 0);
    let heartbeat: (String, i64, i64) = sqlx::query_as(
        "SELECT status, items_seen, items_changed FROM worker_heartbeats
         WHERE worker = 'osm-network-routes'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat.0, "OK");
    assert!(heartbeat.1 > 0);
    let runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM worker_runs WHERE worker = 'osm-network-routes' AND status = 'OK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(runs, 1);
}
