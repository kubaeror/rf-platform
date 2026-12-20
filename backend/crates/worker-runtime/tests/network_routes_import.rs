//! Database and CLI tests for the offline `network-route-import` import.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test network_routes_import -- --ignored`

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_routes::RouteImportFormat;
use worker_runtime::network_routes_import::{
    RouteImportOptions, SourceGateState, check_route_source_gate, import_routes,
    record_failed_route_run,
};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/network")
        .join(name)
}

type OsmLandingRow = (
    String,
    String,
    String,
    String,
    Option<i64>,
    String,
    bool,
    bool,
    Option<f64>,
    Option<f64>,
    String,
    String,
);
type RouteDetailsRow = (
    Vec<String>,
    Option<f64>,
    Option<f64>,
    Option<i16>,
    Option<i16>,
    String,
);
type OsmSegmentRow = (
    String,
    String,
    bool,
    String,
    i32,
    i32,
    String,
    Option<String>,
    Option<String>,
    bool,
);
type SegmentEndpointRow = (String, Option<i64>, Option<i64>, Option<i64>, Option<i64>);
type PrecisionLandingRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    bool,
    String,
);
type ApproxSegmentRow = (
    String,
    String,
    bool,
    i32,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
);
type CsvRouteRow = (
    bool,
    Vec<String>,
    Option<f64>,
    Option<f64>,
    Option<i16>,
    Option<i16>,
);

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn csv_dir_sha256(dir: &Path) -> String {
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .filter(|(_, path)| path.is_file())
        .collect();
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    for (name, path) in files {
        hasher.update(name.as_bytes());
        hasher.update(std::fs::read(path).unwrap());
    }
    hex::encode(hasher.finalize())
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_landing_points" => "SELECT count(*) FROM network_landing_points",
        "network_routes" => "SELECT count(*) FROM network_routes",
        "network_route_segments" => "SELECT count(*) FROM network_route_segments",
        "network_route_landings" => "SELECT count(*) FROM network_route_landings",
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_cities" => "SELECT count(*) FROM network_cities",
        "network_city_external_refs" => "SELECT count(*) FROM network_city_external_refs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "external_sites" => "SELECT count(*) FROM external_sites",
        "admin_boundaries" => "SELECT count(*) FROM admin_boundaries",
        "city_centroids" => "SELECT count(*) FROM city_centroids",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn route_table_counts(pool: &PgPool) -> [i64; 5] {
    [
        count(pool, "network_landing_points").await,
        count(pool, "network_routes").await,
        count(pool, "network_route_segments").await,
        count(pool, "network_route_landings").await,
        count(pool, "network_import_runs").await,
    ]
}

async fn untouched_counts(pool: &PgPool) -> [i64; 6] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "external_sites").await,
        count(pool, "admin_boundaries").await,
        count(pool, "network_cities").await,
        count(pool, "network_city_external_refs").await,
    ]
}

async fn insert_city(
    pool: &PgPool,
    country_code: &str,
    city_key: &str,
    name: &str,
    longitude: f64,
    latitude: f64,
    external_id: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location,
              source_key, external_id, fetched_at, active)
         VALUES ($1, $2, $3, rf_unaccent(lower($3)),
                 ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                 'GEONAMES', $6, now(), true)
         RETURNING id",
    )
    .bind(country_code)
    .bind(city_key)
    .bind(name)
    .bind(longitude)
    .bind(latitude)
    .bind(external_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Seeds three cities: Warsaw (resolved by city_key), Berlin (resolved only
/// through `network_city_external_refs`) and Gdańsk (resolved by city_key).
async fn seed_cities(pool: &PgPool) -> (i64, i64, i64) {
    let warsaw = insert_city(
        pool,
        "PL",
        "geonames:756135",
        "Warszawa",
        21.0122,
        52.2297,
        "geonames:warszawa",
    )
    .await;
    let berlin = insert_city(
        pool,
        "DE",
        "seed:berlin",
        "Berlin",
        13.405,
        52.52,
        "geonames:berlin",
    )
    .await;
    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         VALUES ('GEONAMES', 'CITY', 'geonames:2950159', $1, 'GeoNames',
                 'PRIMARY', 'HIGH', now(), true)",
    )
    .bind(berlin)
    .execute(pool)
    .await
    .unwrap();
    let gdansk = insert_city(
        pool,
        "PL",
        "geonames:3099434",
        "Gdańsk",
        18.6466,
        54.352,
        "geonames:gdansk",
    )
    .await;
    (warsaw, berlin, gdansk)
}

async fn assert_no_sensitive_columns(pool: &PgPool, table: &str) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = $1",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(!columns.is_empty(), "table {table} must exist");
    for column in columns {
        let lower = column.to_ascii_lowercase();
        for forbidden in ["raw", "email", "phone", "contact"] {
            assert!(
                !lower.contains(forbidden),
                "{table}.{column} exposes forbidden {forbidden} data"
            );
        }
    }
}

async fn table_text(pool: &PgPool, table: &str) -> String {
    let query = match table {
        "network_landing_points" => {
            "SELECT coalesce(string_agg(t::text, ' '), '') FROM network_landing_points t"
        }
        "network_routes" => "SELECT coalesce(string_agg(t::text, ' '), '') FROM network_routes t",
        "network_route_segments" => {
            "SELECT coalesce(string_agg(t::text, ' '), '') FROM network_route_segments t"
        }
        "network_route_landings" => {
            "SELECT coalesce(string_agg(t::text, ' '), '') FROM network_route_landings t"
        }
        "network_import_runs" => {
            "SELECT coalesce(string_agg(t::text, ' '), '') FROM network_import_runs t"
        }
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

async fn assert_no_leaked_values(pool: &PgPool, forbidden: &[&str]) {
    for table in [
        "network_landing_points",
        "network_routes",
        "network_route_segments",
        "network_route_landings",
        "network_import_runs",
    ] {
        let text = table_text(pool, table).await;
        for value in forbidden {
            assert!(
                !text.contains(value),
                "leaked value {value} found in {table}"
            );
        }
    }
}

fn options<'a>(
    source_key: &'a str,
    format: RouteImportFormat,
    path: &'a Path,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> RouteImportOptions<'a> {
    RouteImportOptions {
        source_key,
        format,
        path,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_json_manifest_imports_routes_segments_landings_and_succeeded_run(pool: PgPool) {
    let (warsaw, berlin, _gdansk) = seed_cities(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let bytes = fixture("routes_manifest.json");
    let path = fixture_path("routes_manifest.json");

    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            &path,
            "osm-routes",
            Some("2026-12"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("OSM route manifest import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert!(summary.errors.is_empty());

    let landings: Vec<OsmLandingRow> = sqlx::query_as(
        "SELECT external_id, name, scope, country_code::text, city_id,
                location_precision, active, location IS NOT NULL,
                ST_X(location::geometry)::float8, ST_Y(location::geometry)::float8,
                status, source_key
         FROM network_landing_points
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(landings.len(), 2);
    let landing_by_id = |external_id: &str| {
        landings
            .iter()
            .find(|row| row.0 == external_id)
            .unwrap_or_else(|| panic!("missing landing {external_id}"))
    };
    let waw = landing_by_id("LP-WAW");
    assert_eq!(waw.1, "Synthetic Warsaw Landing");
    assert_eq!(waw.2, "EUROPE");
    assert_eq!(waw.3, "PL");
    assert_eq!(waw.4, Some(warsaw));
    assert_eq!(waw.5, "EXACT_PUBLIC");
    assert!(waw.6);
    assert!(waw.7);
    assert!((waw.8.unwrap() - 21.0122).abs() < 1e-6);
    assert!((waw.9.unwrap() - 52.2297).abs() < 1e-6);
    assert_eq!(waw.10, "ACTIVE");
    assert_eq!(waw.11, "OSM");
    let ber = landing_by_id("LP-BER");
    assert_eq!(ber.3, "DE");
    assert_eq!(ber.4, Some(berlin));
    assert_eq!(ber.5, "EXACT_PUBLIC");
    assert!(ber.6);
    assert!(ber.7);

    let landing_ids: Vec<(String, i64)> = sqlx::query_as(
        "SELECT external_id, id FROM network_landing_points WHERE source_key = 'OSM'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let landing_id = |external_id: &str| {
        landing_ids
            .iter()
            .find(|(id, _)| id == external_id)
            .expect("landing id")
            .1
    };

    let normalized: String = sqlx::query_scalar("SELECT rf_unaccent(lower('Synthetic Fiber A-B'))")
        .fetch_one(&pool)
        .await
        .unwrap();
    let route: (i64, String, String, String, bool, String, bool, String) = sqlx::query_as(
        "SELECT id, name, normalized_name, route_type, cross_border,
                confidence, active, source_key
         FROM network_routes
         WHERE source_key = 'OSM' AND external_id = 'ROUTE-SYN-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let route_id = route.0;
    assert_eq!(route.1, "Synthetic Fiber A-B");
    assert_eq!(route.2, normalized);
    assert_eq!(route.3, "TERRESTRIAL_FIBER");
    assert!(route.4);
    assert_eq!(route.5, "HIGH");
    assert!(route.6);
    assert_eq!(route.7, "OSM");
    let route_details: RouteDetailsRow = sqlx::query_as(
        "SELECT owners, length_km::float8, capacity_gbps::float8,
                fiber_pairs, rfs_year, status
         FROM network_routes WHERE id = $1",
    )
    .bind(route_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        route_details.0,
        vec![
            "Synthetic Fiber Co".to_string(),
            "Synthetic Network Partner".to_string()
        ]
    );
    assert_eq!(route_details.1, Some(120.5));
    assert_eq!(route_details.2, Some(400.0));
    assert_eq!(route_details.3, Some(96));
    assert_eq!(route_details.4, Some(2024));
    assert_eq!(route_details.5, "ACTIVE");

    let segments: Vec<OsmSegmentRow> = sqlx::query_as(
        "SELECT external_id, geometry_kind, is_approximate,
                ST_GeometryType(geom)::text, ST_SRID(geom), ST_NPoints(geom),
                confidence, from_country_code::text, to_country_code::text, active
         FROM network_route_segments
         WHERE route_id = $1 AND source_key = 'OSM'
         ORDER BY external_id",
    )
    .bind(route_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(segments.len(), 2);
    let seg1 = &segments[0];
    assert_eq!(seg1.0, "SEG-SYN-1");
    assert_eq!(seg1.1, "SOURCE_GEOMETRY");
    assert!(!seg1.2);
    assert_eq!(seg1.3, "ST_LineString");
    assert_eq!(seg1.4, 4326);
    assert_eq!(seg1.5, 3);
    assert_eq!(seg1.6, "HIGH");
    assert_eq!(seg1.7.as_deref(), Some("PL"));
    assert_eq!(seg1.8.as_deref(), Some("PL"));
    assert!(seg1.9);
    let seg2 = &segments[1];
    assert_eq!(seg2.0, "SEG-SYN-2");
    assert_eq!(seg2.1, "SOURCE_GEOMETRY");
    assert!(!seg2.2);
    assert_eq!(seg2.3, "ST_LineString");
    assert_eq!(seg2.4, 4326);
    assert_eq!(seg2.5, 3);
    assert_eq!(seg2.6, "MEDIUM");
    assert_eq!(seg2.7.as_deref(), Some("PL"));
    assert_eq!(seg2.8.as_deref(), Some("DE"));
    assert!(seg2.9);

    let segment_endpoints: Vec<SegmentEndpointRow> = sqlx::query_as(
        "SELECT external_id, from_city_id, to_city_id, from_landing_id, to_landing_id
         FROM network_route_segments
         WHERE route_id = $1 AND source_key = 'OSM'
         ORDER BY external_id",
    )
    .bind(route_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        segment_endpoints,
        vec![
            (
                "SEG-SYN-1".to_string(),
                Some(warsaw),
                None,
                None,
                Some(landing_id("LP-WAW"))
            ),
            (
                "SEG-SYN-2".to_string(),
                None,
                None,
                Some(landing_id("LP-WAW")),
                Some(landing_id("LP-BER"))
            ),
        ]
    );

    let route_landings: Vec<(i16, String, bool, String)> = sqlx::query_as(
        "SELECT rl.sequence, lp.external_id, rl.active, rl.source_key
         FROM network_route_landings rl
         JOIN network_landing_points lp ON lp.id = rl.landing_id
         WHERE rl.route_id = $1 AND rl.source_key = 'OSM'
         ORDER BY rl.sequence",
    )
    .bind(route_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        route_landings,
        vec![
            (0, "LP-WAW".to_string(), true, "OSM".to_string()),
            (1, "LP-BER".to_string(), true, "OSM".to_string()),
        ]
    );

    let run: (
        String,
        String,
        String,
        Option<String>,
        String,
        Value,
        Option<String>,
        bool,
    ) = sqlx::query_as(
        "SELECT import_kind, status, dataset_name, dataset_version,
                file_sha256::text, record_counts, error, finished_at IS NOT NULL
         FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'ROUTES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "ROUTES");
    assert_eq!(run.1, "SUCCEEDED");
    assert_eq!(run.2, "osm-routes");
    assert_eq!(run.3.as_deref(), Some("2026-12"));
    assert_eq!(run.4, sha256_hex(&bytes));
    assert_eq!(
        run.5,
        json!({
            "landing_points": 2,
            "routes": 1,
            "segments": 2,
            "route_landings": 2,
            "routes_with_capacity": 1
        })
    );
    assert!(run.6.is_none());
    assert!(run.7);

    let summary_json = serde_json::to_string(&summary).unwrap();
    for forbidden in [
        "ignored@example.test",
        "+48000000000",
        "raw-secret-value",
        "raw-segment",
    ] {
        assert!(!summary_json.contains(forbidden));
    }
    for table in [
        "network_landing_points",
        "network_routes",
        "network_route_segments",
        "network_route_landings",
        "network_import_runs",
    ] {
        assert_no_sensitive_columns(&pool, table).await;
    }
    assert_no_leaked_values(
        &pool,
        &[
            "ignored@example.test",
            "+48000000000",
            "raw-secret-value",
            "raw-segment",
        ],
    )
    .await;
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn helcom_geojson_import_uses_source_geometry_and_approved_gate(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    assert_eq!(
        check_route_source_gate(&pool, "HELCOM_CABLES")
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let attribution: String =
        sqlx::query_scalar("SELECT attribution FROM source_catalog WHERE key = 'HELCOM_CABLES'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(attribution.contains("HELCOM"));

    let bytes = fixture("routes.geojson");
    let path = fixture_path("routes.geojson");
    let summary = import_routes(
        &pool,
        options(
            "HELCOM_CABLES",
            RouteImportFormat::GeoJson,
            &path,
            "helcom-holas3",
            Some("2023"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("HELCOM GeoJSON import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);
    assert!(summary.errors.is_empty());

    let routes: Vec<(String, String, String, String, bool, bool, String)> = sqlx::query_as(
        "SELECT external_id, route_type, status, cross_border::text,
                length_km IS NULL, capacity_gbps IS NULL, source_key
         FROM network_routes
         WHERE source_key = 'HELCOM_CABLES'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].0, "GEO-ROUTE-1");
    assert_eq!(routes[0].1, "TERRESTRIAL_FIBER");
    assert_eq!(routes[0].2, "ACTIVE");
    assert_eq!(routes[0].3, "false");
    assert!(!routes[0].4);
    assert!(!routes[0].5);
    assert_eq!(routes[0].6, "HELCOM_CABLES");
    assert_eq!(routes[1].0, "GEO-ROUTE-2");
    assert_eq!(routes[1].1, "SUBMARINE_CABLE");
    assert_eq!(routes[1].2, "PLANNED");
    assert_eq!(routes[1].3, "false");
    assert!(routes[1].4);
    assert!(routes[1].5);

    let segments: Vec<(String, String, bool, String, i32, bool)> = sqlx::query_as(
        "SELECT s.external_id, s.geometry_kind, s.is_approximate,
                ST_GeometryType(s.geom)::text, ST_NPoints(s.geom), s.active
         FROM network_route_segments s
         JOIN network_routes r ON r.id = s.route_id
         WHERE s.source_key = 'HELCOM_CABLES'
         ORDER BY r.external_id, s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        segments,
        vec![
            (
                "GEO-ROUTE-1:0".to_string(),
                "SOURCE_GEOMETRY".to_string(),
                false,
                "ST_LineString".to_string(),
                3,
                true,
            ),
            (
                "GEO-ROUTE-2:0".to_string(),
                "SOURCE_GEOMETRY".to_string(),
                false,
                "ST_LineString".to_string(),
                2,
                true,
            ),
            (
                "GEO-ROUTE-2:1".to_string(),
                "SOURCE_GEOMETRY".to_string(),
                false,
                "ST_LineString".to_string(),
                3,
                true,
            ),
        ]
    );

    let counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'HELCOM_CABLES' AND import_kind = 'ROUTES'
           AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts,
        json!({
            "landing_points": 0,
            "routes": 2,
            "segments": 3,
            "route_landings": 0,
            "routes_with_capacity": 1
        })
    );
    assert_no_leaked_values(
        &pool,
        &["ignored@example.test", "+48000000000", "raw-secret-value"],
    )
    .await;
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn approximations_landing_precision_and_external_landing_are_honest(pool: PgPool) {
    let (warsaw, berlin, gdansk) = seed_cities(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let manifest = json!({
        "dataset_version": "synthetic-approx-1",
        "landing_points": [
            {
                "external_id": "LP-EXACT",
                "name": "Exact Landing",
                "scope": "EUROPE",
                "country_code": "PL",
                "lat": 52.4,
                "lon": 20.0,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-NEAR",
                "name": "Near Warsaw Landing",
                "scope": "EUROPE",
                "country_code": "PL",
                "lat": 52.24,
                "lon": 21.02,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-BER",
                "name": "Near Berlin Landing",
                "scope": "EUROPE",
                "country_code": "DE",
                "lat": 52.52,
                "lon": 13.405,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-CITY",
                "name": "City Precision Landing",
                "scope": "EUROPE",
                "country_code": "PL",
                "precision": "CITY",
                "city_ref": "geonames:756135",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-UNKNOWN",
                "name": "Unknown Precision Landing",
                "scope": "EUROPE",
                "country_code": "PL",
                "precision": "UNKNOWN",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-EXT",
                "name": "External Landing",
                "scope": "EXTERNAL",
                "external_country_code": "US",
                "external_country_name": "United States",
                "lat": 40.7,
                "lon": -74.0,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            }
        ],
        "routes": [
            {
                "external_id": "APPROX-1",
                "name": "Approximation Test Route",
                "route_type": "TERRESTRIAL_FIBER",
                "status": "ACTIVE",
                "owners": ["Synthetic Owner"],
                "confidence": "HIGH",
                "landings": ["LP-CITY", "LP-EXACT"],
                "segments": [
                    {
                        "external_id": "S-STRAIGHT",
                        "from": {"kind": "city", "ref": "geonames:756135"},
                        "to": {"kind": "landing", "ref": "LP-NEAR"},
                        "geometry_kind": "STRAIGHT_APPROX",
                        "is_approximate": true,
                        "confidence": "MEDIUM"
                    },
                    {
                        "external_id": "S-CURVED",
                        "from": {"kind": "landing", "ref": "LP-NEAR"},
                        "to": {"kind": "landing", "ref": "LP-EXACT"},
                        "geometry_kind": "CURVED_APPROX",
                        "is_approximate": true,
                        "confidence": "MEDIUM"
                    },
                    {
                        "external_id": "S-EXACT",
                        "from": {"kind": "city", "ref": "geonames:3099434"},
                        "to": {"kind": "landing", "ref": "LP-NEAR"},
                        "geometry": {
                            "type": "LineString",
                            "coordinates": [[18.6466, 54.352], [20.0, 52.0], [21.0122, 52.2297]]
                        },
                        "geometry_kind": "SOURCE_GEOMETRY",
                        "is_approximate": false,
                        "confidence": "HIGH"
                    }
                ]
            },
            {
                "external_id": "CROSS-EXPLICIT",
                "name": "Explicit Cross Border False",
                "route_type": "TERRESTRIAL_FIBER",
                "status": "ACTIVE",
                "cross_border": false,
                "owners": ["Synthetic Owner B"],
                "confidence": "HIGH",
                "landings": ["LP-BER"],
                "segments": [
                    {
                        "external_id": "S-CROSS",
                        "from": {"kind": "city", "ref": "geonames:756135"},
                        "to": {"kind": "landing", "ref": "LP-BER"},
                        "geometry": {
                            "type": "LineString",
                            "coordinates": [[21.0122, 52.2297], [13.405, 52.52]]
                        },
                        "geometry_kind": "SOURCE_GEOMETRY",
                        "is_approximate": false,
                        "confidence": "HIGH"
                    }
                ]
            },
            {
                "external_id": "SUB-EXT",
                "name": "External Landing Cable",
                "route_type": "SUBMARINE_CABLE",
                "status": "PLANNED",
                "owners": [],
                "confidence": "MEDIUM",
                "landings": ["LP-CITY"],
                "segments": [
                    {
                        "external_id": "S-EXT",
                        "from": {"kind": "city", "ref": "geonames:756135"},
                        "to": {"kind": "landing", "ref": "LP-EXT"},
                        "geometry": {
                            "type": "LineString",
                            "coordinates": [[21.0122, 52.2297], [-74.0, 40.7]]
                        },
                        "geometry_kind": "SOURCE_GEOMETRY",
                        "is_approximate": false,
                        "confidence": "MEDIUM"
                    }
                ]
            }
        ]
    });
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let path = Path::new("synthetic-approximations.json");
    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "approx-test",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect("approximation import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(summary.rejected, 0);
    assert!(summary.errors.is_empty());

    let landings: Vec<PrecisionLandingRow> = sqlx::query_as(
        "SELECT external_id, scope, country_code::text, external_country_code::text,
                external_country_name, city_id, location IS NOT NULL, location_precision
         FROM network_landing_points
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let landing = |external_id: &str| {
        landings
            .iter()
            .find(|row| row.0 == external_id)
            .unwrap_or_else(|| panic!("missing landing {external_id}"))
    };
    let exact = landing("LP-EXACT");
    assert_eq!(exact.1, "EUROPE");
    assert_eq!(exact.2.as_deref(), Some("PL"));
    assert_eq!(exact.5, None);
    assert!(exact.6);
    assert_eq!(exact.7, "EXACT_PUBLIC");
    let near = landing("LP-NEAR");
    assert_eq!(near.5, Some(warsaw));
    assert_eq!(near.7, "EXACT_PUBLIC");
    let berlin_landing = landing("LP-BER");
    assert_eq!(berlin_landing.5, Some(berlin));
    assert_eq!(berlin_landing.2.as_deref(), Some("DE"));
    let city = landing("LP-CITY");
    assert_eq!(city.5, Some(warsaw));
    assert!(!city.6);
    assert_eq!(city.7, "CITY");
    let unknown = landing("LP-UNKNOWN");
    assert_eq!(unknown.5, None);
    assert!(!unknown.6);
    assert_eq!(unknown.7, "UNKNOWN");
    let ext = landing("LP-EXT");
    assert_eq!(ext.1, "EXTERNAL");
    assert_eq!(ext.2, None);
    assert_eq!(ext.3.as_deref(), Some("US"));
    assert_eq!(ext.4.as_deref(), Some("United States"));
    assert_eq!(ext.5, None);
    assert!(ext.6);
    assert_eq!(ext.7, "EXACT_PUBLIC");

    let landing_ids: Vec<(String, i64)> = sqlx::query_as(
        "SELECT external_id, id FROM network_landing_points WHERE source_key = 'OSM'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let lid = |external_id: &str| {
        landing_ids
            .iter()
            .find(|(id, _)| id == external_id)
            .expect("landing id")
            .1
    };

    let segments: Vec<ApproxSegmentRow> = sqlx::query_as(
        "SELECT s.external_id, s.geometry_kind, s.is_approximate, ST_NPoints(s.geom),
                    s.from_city_id, s.to_city_id, s.from_country_code::text, s.to_country_code::text
             FROM network_route_segments s
             JOIN network_routes r ON r.id = s.route_id
             WHERE s.source_key = 'OSM'
             ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let segment = |external_id: &str| {
        segments
            .iter()
            .find(|row| row.0 == external_id)
            .unwrap_or_else(|| panic!("missing segment {external_id}"))
    };
    let straight = segment("S-STRAIGHT");
    assert_eq!(straight.1, "STRAIGHT_APPROX");
    assert!(straight.2);
    assert_eq!(straight.3, 2);
    assert_eq!(straight.4, Some(warsaw));
    assert_eq!(straight.5, None);
    assert_eq!(straight.6.as_deref(), Some("PL"));
    assert_eq!(straight.7.as_deref(), Some("PL"));
    let curved = segment("S-CURVED");
    assert_eq!(curved.1, "CURVED_APPROX");
    assert!(curved.2);
    assert_eq!(curved.3, 17);
    let exact_segment = segment("S-EXACT");
    assert_eq!(exact_segment.1, "SOURCE_GEOMETRY");
    assert!(!exact_segment.2);
    assert_eq!(exact_segment.3, 3);
    assert_eq!(exact_segment.4, Some(gdansk));
    let cross = segment("S-CROSS");
    assert_eq!(cross.1, "SOURCE_GEOMETRY");
    assert!(!cross.2);
    let ext_segment = segment("S-EXT");
    assert_eq!(ext_segment.7, None);

    let ext_seg_endpoints: (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT from_city_id, to_landing_id FROM network_route_segments
         WHERE source_key = 'OSM' AND external_id = 'S-EXT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ext_seg_endpoints, (Some(warsaw), Some(lid("LP-EXT"))));

    let routes: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, cross_border FROM network_routes
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        routes,
        vec![
            ("APPROX-1".to_string(), false),
            ("CROSS-EXPLICIT".to_string(), false),
            ("SUB-EXT".to_string(), false),
        ]
    );

    let route_landings: Vec<(String, i16, String)> = sqlx::query_as(
        "SELECT r.external_id, rl.sequence, lp.external_id
         FROM network_route_landings rl
         JOIN network_routes r ON r.id = rl.route_id
         JOIN network_landing_points lp ON lp.id = rl.landing_id
         WHERE rl.source_key = 'OSM'
         ORDER BY r.external_id, rl.sequence",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        route_landings,
        vec![
            ("APPROX-1".to_string(), 0, "LP-CITY".to_string()),
            ("APPROX-1".to_string(), 1, "LP-EXACT".to_string()),
            ("APPROX-1".to_string(), 2, "LP-NEAR".to_string()),
            ("CROSS-EXPLICIT".to_string(), 0, "LP-BER".to_string()),
            ("SUB-EXT".to_string(), 0, "LP-CITY".to_string()),
            ("SUB-EXT".to_string(), 1, "LP-EXT".to_string()),
        ]
    );

    let counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OSM' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts,
        json!({
            "landing_points": 6,
            "routes": 3,
            "segments": 5,
            "route_landings": 6,
            "routes_with_capacity": 0
        })
    );
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unknown_city_landing_and_missing_endpoint_geometry_roll_back_everything(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let path = Path::new("validation.json");

    let unknown_city = json!({
        "landing_points": [{
            "external_id": "LP-OK",
            "name": "Landing OK",
            "scope": "EUROPE",
            "country_code": "PL",
            "lat": 52.2297,
            "lon": 21.0122,
            "precision": "EXACT_PUBLIC",
            "city_ref": "geonames:756135",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "R-BAD-CITY",
            "name": "Bad City Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-OK"],
            "segments": [{
                "external_id": "S-BAD-CITY",
                "from": {"kind": "city", "ref": "geonames:does-not-exist"},
                "to": {"kind": "landing", "ref": "LP-OK"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [20.0, 52.0]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&unknown_city).unwrap();
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "bad-city",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("unknown city must fail");
    assert!(error.to_string().contains("unknown_city"), "{error:#}");
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let unknown_landing = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-BAD-LANDING",
            "name": "Bad Landing Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": [],
            "segments": [{
                "external_id": "S-BAD-LANDING",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-DOES-NOT-EXIST"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [20.0, 52.0]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&unknown_landing).unwrap();
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "bad-landing",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("unknown landing must fail");
    assert!(error.to_string().contains("unknown_landing"), "{error:#}");
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let missing_endpoint_geometry = json!({
        "landing_points": [{
            "external_id": "LP-NOLOC",
            "name": "No Location Landing",
            "scope": "EUROPE",
            "country_code": "PL",
            "precision": "UNKNOWN",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "R-MISSING-GEOM",
            "name": "Missing Endpoint Geom",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": ["LP-NOLOC"],
            "segments": [{
                "external_id": "S-MISSING-GEOM",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-NOLOC"},
                "geometry_kind": "STRAIGHT_APPROX",
                "is_approximate": true,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&missing_endpoint_geometry).unwrap();
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "missing-geom",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("missing endpoint geometry must fail");
    assert!(
        error.to_string().contains("missing_endpoint_geometry"),
        "{error:#}"
    );
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let bad_owner = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-BAD-OWNER",
            "name": "Bad Owner Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["bad@example.test"],
            "confidence": "MEDIUM",
            "landings": ["LP-NONE"],
            "segments": []
        }]
    });
    let bytes = serde_json::to_vec(&bad_owner).unwrap();
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "bad-owner",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("owner with @ must be rejected");
    assert!(!error.to_string().contains("bad@example.test"));
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dry_run_gate_pending_disabled_approved_consent_and_ofds_arcep(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let bytes = fixture("routes_manifest.json");
    let path = fixture_path("routes_manifest.json");

    assert_eq!(
        check_route_source_gate(&pool, "OPEN_FIBRE_DATA")
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    assert_eq!(
        check_route_source_gate(&pool, "NO_SUCH_ROUTE_SOURCE")
            .await
            .unwrap(),
        SourceGateState::Missing
    );
    let missing_error = import_routes(
        &pool,
        options(
            "NO_SUCH_ROUTE_SOURCE",
            RouteImportFormat::Json,
            &path,
            "missing-blocked",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("missing source non-dry import is blocked by the source gate");
    assert_eq!(
        missing_error.to_string(),
        "source gate blocked: NO_SUCH_ROUTE_SOURCE"
    );
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let dry_open = import_routes(
        &pool,
        options(
            "OPEN_FIBRE_DATA",
            RouteImportFormat::Json,
            &path,
            "open-dry",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run pending is allowed");
    assert_eq!(dry_open.accepted, 1);
    assert_eq!(dry_open.rejected, 0);
    assert_eq!(dry_open.skipped, 0);
    assert!(dry_open.errors.is_empty());
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let error = import_routes(
        &pool,
        options(
            "OPEN_FIBRE_DATA",
            RouteImportFormat::Json,
            &path,
            "open-blocked",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("pending source non-dry import must be blocked");
    assert_eq!(error.to_string(), "source gate blocked: OPEN_FIBRE_DATA");
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        check_route_source_gate(&pool, "OSM").await.unwrap(),
        SourceGateState::Disabled
    );
    let dry_disabled = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            &path,
            "disabled-dry",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run disabled is allowed");
    assert_eq!(dry_disabled.accepted, 1);
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            &path,
            "disabled-blocked",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("disabled source must be blocked");
    assert_eq!(error.to_string(), "source gate blocked: OSM");
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        check_route_source_gate(&pool, "OSM").await.unwrap(),
        SourceGateState::Approved
    );

    let dry_approved = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            &path,
            "approved-dry",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run approved writes nothing");
    assert_eq!(dry_approved.accepted, 1);
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved'
         WHERE key = 'OPEN_FIBRE_DATA'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_route_source_gate(&pool, "OPEN_FIBRE_DATA")
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let open_summary = import_routes(
        &pool,
        options(
            "OPEN_FIBRE_DATA",
            RouteImportFormat::Json,
            &path,
            "ofds-offline",
            Some("ofds-0.4"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("approved OPEN_FIBRE_DATA imports");
    assert_eq!(open_summary.accepted, 1);
    let open_counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OPEN_FIBRE_DATA' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open_counts["routes"], 1);

    assert_eq!(
        check_route_source_gate(&pool, "ARCEP_COVERAGE")
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let arcep_geojson = fixture("routes.geojson");
    let arcep_path = fixture_path("routes.geojson");
    let arcep_summary = import_routes(
        &pool,
        options(
            "ARCEP_COVERAGE",
            RouteImportFormat::GeoJson,
            &arcep_path,
            "arcep-offline",
            None,
            false,
        ),
        &arcep_geojson,
    )
    .await
    .expect("ARCEP GeoJSON import");
    assert_eq!(arcep_summary.accepted, 2);

    sqlx::query("ALTER TABLE source_catalog DROP CONSTRAINT source_catalog_consent_chk")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required, consent_reference, consent_date)
         VALUES ('TEST_ROUTE_CONSENT', 'Test Route Consent Source', 'NETWORK_INFRA',
                 'Synthetic licence', 'Synthetic attribution', true, 'FREE_NO_KEY', true,
                 'https://example.invalid/terms', 'approved', 'Synthetic privacy review',
                 'WEEKLY', 3600, 2, 86400, 'MEDIUM', true, NULL, NULL)",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_route_source_gate(&pool, "TEST_ROUTE_CONSENT")
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    let error = import_routes(
        &pool,
        options(
            "TEST_ROUTE_CONSENT",
            RouteImportFormat::Json,
            &path,
            "consent-blocked",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("approved consent-required source without evidence is blocked");
    assert_eq!(error.to_string(), "source gate blocked: TEST_ROUTE_CONSENT");
    sqlx::query(
        "UPDATE source_catalog
         SET consent_reference = 'CONSENT-ROUTE-2026-12-18', consent_date = DATE '2026-12-18'
         WHERE key = 'TEST_ROUTE_CONSENT'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_route_source_gate(&pool, "TEST_ROUTE_CONSENT")
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let consent_summary = import_routes(
        &pool,
        options(
            "TEST_ROUTE_CONSENT",
            RouteImportFormat::Json,
            &path,
            "consent-approved",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect("consent-approved source imports");
    assert_eq!(consent_summary.accepted, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn second_import_soft_deletes_only_own_source_missing_rows(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let first_bytes = fixture("routes_manifest.json");
    let first_path = fixture_path("routes_manifest.json");
    let first = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            &first_path,
            "osm-v1",
            Some("1"),
            false,
        ),
        &first_bytes,
    )
    .await
    .expect("first OSM import");
    assert_eq!(first.accepted, 1);
    assert_eq!(first.deactivated, 0);

    let helcom_bytes = fixture("routes.geojson");
    let helcom_path = fixture_path("routes.geojson");
    import_routes(
        &pool,
        options(
            "HELCOM_CABLES",
            RouteImportFormat::GeoJson,
            &helcom_path,
            "helcom-v1",
            None,
            false,
        ),
        &helcom_bytes,
    )
    .await
    .expect("HELCOM import");

    let second_manifest = json!({
        "landing_points": [{
            "external_id": "LP-WAW",
            "name": "Synthetic Warsaw Landing",
            "scope": "EUROPE",
            "country_code": "PL",
            "lat": 52.2297,
            "lon": 21.0122,
            "precision": "EXACT_PUBLIC",
            "city_ref": "geonames:756135",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "ROUTE-SYN-2",
            "name": "Synthetic Replacement Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Synthetic Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-WAW"],
            "segments": [{
                "external_id": "SEG-NEW-1",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-WAW"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [20.0, 52.0]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let second_bytes = serde_json::to_vec(&second_manifest).unwrap();
    let second_path = Path::new("second.json");
    let second = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            second_path,
            "osm-v2",
            Some("2"),
            false,
        ),
        &second_bytes,
    )
    .await
    .expect("second OSM import");
    assert_eq!(second.accepted, 1);
    assert!(second.deactivated >= 2);

    let landing_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_landing_points
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        landing_active,
        vec![("LP-BER".to_string(), false), ("LP-WAW".to_string(), true),]
    );

    let route_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        route_active,
        vec![
            ("ROUTE-SYN-1".to_string(), false),
            ("ROUTE-SYN-2".to_string(), true),
        ]
    );

    let segment_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_route_segments
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        segment_active,
        vec![
            ("SEG-NEW-1".to_string(), true),
            ("SEG-SYN-1".to_string(), false),
            ("SEG-SYN-2".to_string(), false),
        ]
    );

    let inactive_route_active_links: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM network_route_landings rl
         JOIN network_routes r ON r.id = rl.route_id
         WHERE r.source_key = 'OSM' AND r.external_id = 'ROUTE-SYN-1' AND rl.active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive_route_active_links, 0);

    let helcom_routes: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes
         WHERE source_key = 'HELCOM_CABLES' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        helcom_routes,
        vec![
            ("GEO-ROUTE-1".to_string(), true),
            ("GEO-ROUTE-2".to_string(), true),
        ]
    );
    let helcom_segments: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_route_segments
         WHERE source_key = 'HELCOM_CABLES' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(helcom_segments, 3);

    let osm_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs
         WHERE source_key = 'OSM' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(osm_runs, 2);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn csv_dir_import_hashes_sorted_files_and_writes(pool: PgPool) {
    let (warsaw, berlin, _gdansk) = seed_cities(&pool).await;
    let dir = fixture_path("csv");
    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::CsvDir,
            &dir,
            "osm-csv",
            Some("csv-1"),
            false,
        ),
        b"ignored-file-bytes",
    )
    .await
    .expect("CSV dir import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.rejected, 0);
    assert!(summary.errors.is_empty());

    let landings: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT external_id, city_id FROM network_landing_points
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        landings,
        vec![
            ("LP-BER".to_string(), Some(berlin)),
            ("LP-WAW".to_string(), Some(warsaw)),
        ]
    );
    let route: CsvRouteRow = sqlx::query_as(
        "SELECT cross_border, owners, length_km::float8, capacity_gbps::float8,
                    fiber_pairs, rfs_year
             FROM network_routes WHERE source_key = 'OSM' AND external_id = 'ROUTE-CSV-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(route.0);
    assert_eq!(
        route.1,
        vec![
            "Synthetic Owner A".to_string(),
            "Synthetic Owner B".to_string()
        ]
    );
    assert_eq!(route.2, Some(120.5));
    assert_eq!(route.3, Some(400.0));
    assert_eq!(route.4, Some(96));
    assert_eq!(route.5, Some(2024));

    let sha: String = sqlx::query_scalar(
        "SELECT file_sha256::text FROM network_import_runs
         WHERE source_key = 'OSM' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sha, csv_dir_sha256(&dir));
    assert_ne!(sha, sha256_hex(b"ignored-file-bytes"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dry_run_reports_validation_issues_without_writing_or_leaking_values(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let manifest = json!({
        "contact_email": "secret@example.test",
        "landing_points": [
            {
                "external_id": "LP-DUP",
                "name": "First Duplicate",
                "scope": "EUROPE",
                "country_code": "PL",
                "lat": 52.0,
                "lon": 21.0,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE",
                "phone": "+48111222333"
            },
            {
                "external_id": "LP-DUP",
                "name": "Second Duplicate",
                "scope": "EUROPE",
                "country_code": "PL",
                "lat": 52.1,
                "lon": 21.1,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE",
                "raw": {"contact": "secret-raw"}
            }
        ],
        "routes": [{
            "external_id": "R-SAME",
            "name": "Same Endpoint Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-DUP"],
            "contact_email": "secret-route@example.test",
            "segments": [{
                "external_id": "S-SAME",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "city", "ref": "geonames:756135"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0], [21.1, 52.1]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM",
                "raw": "secret-segment"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let path = Path::new("validation.json");
    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "dry-validation",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run returns summary with validation issues");
    assert_eq!(summary.accepted, 0);
    assert!(summary.rejected >= 2);
    assert_eq!(summary.skipped, 0);
    let codes: Vec<&str> = summary
        .errors
        .iter()
        .map(|issue| issue.code.as_str())
        .collect();
    assert!(codes.contains(&"duplicate_landing_id"), "{codes:?}");
    assert!(codes.contains(&"same_endpoint"), "{codes:?}");
    let summary_json = serde_json::to_string(&summary).unwrap();
    for forbidden in [
        "secret@example.test",
        "+48111222333",
        "secret-raw",
        "secret-route@example.test",
        "secret-segment",
    ] {
        assert!(!summary_json.contains(forbidden));
    }
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let invalid_geometry = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-BAD-GEOM",
            "name": "Bad Geometry",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": [],
            "contact_email": "secret@example.test",
            "segments": [{
                "external_id": "S-BAD-GEOM",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "city", "ref": "geonames:3099434"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&invalid_geometry).unwrap();
    let error = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "bad-geometry",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect_err("malformed geometry is rejected");
    assert!(!error.to_string().contains("secret@example.test"));
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_import_run_can_be_recorded_without_sensitive_values(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let manifest = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-FAIL",
            "name": "Failing Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "contact_email": "secret@example.test",
            "landings": [],
            "segments": [{
                "external_id": "S-FAIL",
                "from": {"kind": "city", "ref": "geonames:missing"},
                "to": {"kind": "city", "ref": "geonames:756135"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0], [21.1, 52.1]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let path = Path::new("failed.json");
    let import_options = options(
        "OSM",
        RouteImportFormat::Json,
        path,
        "failed-ds",
        Some("v1"),
        false,
    );
    let error = import_routes(&pool, import_options, &bytes)
        .await
        .expect_err("unknown city fails");
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);

    let sensitive_error = format!(
        "{} https://user:pass@example.test/db?token=secret secret@example.test postgres://rf:rf_dev_password@localhost/db",
        error
    );
    record_failed_route_run(&pool, import_options, &bytes, &sensitive_error)
        .await
        .expect("record failed run");
    let runs = route_table_counts(&pool).await;
    assert_eq!(runs, [0, 0, 0, 0, 1]);
    let run: (
        String,
        String,
        String,
        Option<String>,
        String,
        Value,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT import_kind, status, dataset_name, dataset_version,
                    file_sha256::text, record_counts, error
             FROM network_import_runs WHERE source_key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "ROUTES");
    assert_eq!(run.1, "FAILED");
    assert_eq!(run.2, "failed-ds");
    assert_eq!(run.3.as_deref(), Some("v1"));
    assert_eq!(run.4, sha256_hex(&bytes));
    assert_eq!(run.5, json!({}));
    let error_text = run.6.expect("failed error recorded");
    assert!(error_text.contains("unknown_city"));
    assert!(error_text.contains("[redacted]"));
    for forbidden in [
        "secret@example.test",
        "https://",
        "user:pass",
        "token=secret",
        "rf_dev_password",
        "geonames:missing",
        "+48",
    ] {
        assert!(!error_text.contains(forbidden), "{error_text}");
    }
    assert_no_leaked_values(&pool, &["secret@example.test"]).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn db_only_landing_references_resolve_while_missing_ones_are_reported(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let path = Path::new("db-landing.json");
    let first = json!({
        "landing_points": [{
            "external_id": "LP-DB",
            "name": "Existing DB Landing",
            "scope": "EUROPE",
            "country_code": "PL",
            "lat": 52.2297,
            "lon": 21.0122,
            "precision": "EXACT_PUBLIC",
            "city_ref": "geonames:756135",
            "status": "ACTIVE"
        }],
        "routes": []
    });
    let first_bytes = serde_json::to_vec(&first).unwrap();
    let first_summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "db-landing-seed",
            None,
            false,
        ),
        &first_bytes,
    )
    .await
    .expect("seed landing import");
    assert_eq!(first_summary.accepted, 0);

    let second = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-DB-LANDING",
            "name": "Route Using DB Landing",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": ["LP-DB"],
            "segments": [{
                "external_id": "S-DB-LANDING",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-DB"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [21.1, 52.3]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let second_bytes = serde_json::to_vec(&second).unwrap();

    let dry = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "db-landing-dry",
            None,
            true,
        ),
        &second_bytes,
    )
    .await
    .expect("dry run resolves DB landing");
    assert_eq!(dry.accepted, 1);
    assert_eq!(dry.rejected, 0);

    let second_summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "db-landing-import",
            None,
            false,
        ),
        &second_bytes,
    )
    .await
    .expect("import resolves DB landing");
    assert_eq!(second_summary.accepted, 1);
    let linked: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM network_route_landings rl
         JOIN network_routes r ON r.id = rl.route_id
         JOIN network_landing_points lp ON lp.id = rl.landing_id
         WHERE r.source_key = 'OSM' AND r.external_id = 'R-DB-LANDING'
           AND lp.external_id = 'LP-DB' AND rl.active AND lp.active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(linked, 1);
    let db_landing_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_landing_points
         WHERE source_key = 'OSM' AND external_id = 'LP-DB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(db_landing_active);

    let missing = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-MISSING",
            "name": "Route Using Missing Landing",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": ["LP-ABSENT"],
            "segments": []
        }]
    });
    let missing_bytes = serde_json::to_vec(&missing).unwrap();
    let missing_dry = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "missing-dry",
            None,
            true,
        ),
        &missing_bytes,
    )
    .await
    .expect("dry run reports missing landing");
    assert!(missing_dry.rejected >= 1);
    assert!(
        missing_dry
            .errors
            .iter()
            .any(|issue| issue.code == "unknown_landing")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dry_run_validates_city_landing_and_endpoint_geometry_without_writes(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let path = Path::new("dry-endpoints.json");

    let invalid_city = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-DRY-CITY",
            "name": "Dry Invalid City",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": [],
            "segments": [{
                "external_id": "S-DRY-CITY",
                "from": {"kind": "city", "ref": "geonames:does-not-exist"},
                "to": {"kind": "city", "ref": "geonames:756135"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0], [21.1, 52.1]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&invalid_city).unwrap();
    let summary = import_routes(
        &pool,
        options("OSM", RouteImportFormat::Json, path, "dry-city", None, true),
        &bytes,
    )
    .await
    .expect("dry run returns summary for unknown city");
    assert_eq!(summary.accepted, 0);
    assert!(summary.rejected >= 1);
    assert!(
        summary
            .errors
            .iter()
            .any(|issue| issue.code == "unknown_city"),
        "{:?}",
        summary.errors
    );

    let invalid_landing = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-DRY-LANDING",
            "name": "Dry Invalid Landing",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": [],
            "segments": [{
                "external_id": "S-DRY-LANDING",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-DOES-NOT-EXIST"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0], [21.1, 52.1]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&invalid_landing).unwrap();
    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "dry-landing",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run returns summary for unknown landing");
    assert_eq!(summary.accepted, 0);
    assert!(summary.rejected >= 1);
    assert!(
        summary
            .errors
            .iter()
            .any(|issue| issue.code == "unknown_landing"),
        "{:?}",
        summary.errors
    );

    let missing_geometry = json!({
        "landing_points": [{
            "external_id": "LP-DRY-NOLOC",
            "name": "Dry No Location Landing",
            "scope": "EUROPE",
            "country_code": "PL",
            "precision": "UNKNOWN",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "R-DRY-GEOM",
            "name": "Dry Missing Endpoint Geometry",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": [],
            "confidence": "MEDIUM",
            "landings": ["LP-DRY-NOLOC"],
            "segments": [{
                "external_id": "S-DRY-GEOM",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-DRY-NOLOC"},
                "geometry_kind": "STRAIGHT_APPROX",
                "is_approximate": true,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let bytes = serde_json::to_vec(&missing_geometry).unwrap();
    let summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "dry-geometry",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run returns summary for missing endpoint geometry");
    assert_eq!(summary.accepted, 0);
    assert!(summary.rejected >= 1);
    assert!(
        summary
            .errors
            .iter()
            .any(|issue| issue.code == "missing_endpoint_geometry"),
        "{:?}",
        summary.errors
    );

    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 0]);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn reimport_active_route_reconciles_stale_segments_and_route_landings(pool: PgPool) {
    let _cities = seed_cities(&pool).await;
    let path = Path::new("reconcile.json");

    let first = json!({
        "landing_points": [
            {
                "external_id": "LP-A",
                "name": "Landing A",
                "scope": "EUROPE",
                "country_code": "PL",
                "lat": 52.2297,
                "lon": 21.0122,
                "precision": "EXACT_PUBLIC",
                "city_ref": "geonames:756135",
                "status": "ACTIVE"
            },
            {
                "external_id": "LP-B",
                "name": "Landing B",
                "scope": "EUROPE",
                "country_code": "DE",
                "lat": 52.52,
                "lon": 13.405,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            }
        ],
        "routes": [{
            "external_id": "R-RECONCILE",
            "name": "Reconcile Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-A", "LP-B"],
            "segments": [
                {
                    "external_id": "S-OLD-1",
                    "from": {"kind": "city", "ref": "geonames:756135"},
                    "to": {"kind": "landing", "ref": "LP-A"},
                    "geometry": {
                        "type": "LineString",
                        "coordinates": [[21.0122, 52.2297], [21.1, 52.3]]
                    },
                    "geometry_kind": "SOURCE_GEOMETRY",
                    "is_approximate": false,
                    "confidence": "MEDIUM"
                },
                {
                    "external_id": "S-OLD-2",
                    "from": {"kind": "landing", "ref": "LP-A"},
                    "to": {"kind": "landing", "ref": "LP-B"},
                    "geometry": {
                        "type": "LineString",
                        "coordinates": [[21.0122, 52.2297], [13.405, 52.52]]
                    },
                    "geometry_kind": "SOURCE_GEOMETRY",
                    "is_approximate": false,
                    "confidence": "MEDIUM"
                }
            ]
        }]
    });
    let first_bytes = serde_json::to_vec(&first).unwrap();
    let first_summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "reconcile-v1",
            None,
            false,
        ),
        &first_bytes,
    )
    .await
    .expect("first reconcile import");
    assert_eq!(first_summary.accepted, 1);

    let second = json!({
        "landing_points": [{
            "external_id": "LP-A",
            "name": "Landing A",
            "scope": "EUROPE",
            "country_code": "PL",
            "lat": 52.2297,
            "lon": 21.0122,
            "precision": "EXACT_PUBLIC",
            "city_ref": "geonames:756135",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "R-RECONCILE",
            "name": "Reconcile Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-A"],
            "segments": [{
                "external_id": "S-NEW-1",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-A"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [21.1, 52.3]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let second_bytes = serde_json::to_vec(&second).unwrap();
    let second_summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "reconcile-v2",
            None,
            false,
        ),
        &second_bytes,
    )
    .await
    .expect("second reconcile import");
    assert_eq!(second_summary.accepted, 1);

    let segments_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_route_segments
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        segments_active,
        vec![
            ("S-NEW-1".to_string(), true),
            ("S-OLD-1".to_string(), false),
            ("S-OLD-2".to_string(), false),
        ]
    );
    let landings_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_landing_points
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        landings_active,
        vec![("LP-A".to_string(), true), ("LP-B".to_string(), false),]
    );
    let route_landings: Vec<(String, i16, bool)> = sqlx::query_as(
        "SELECT lp.external_id, rl.sequence, rl.active
         FROM network_route_landings rl
         JOIN network_routes r ON r.id = rl.route_id
         JOIN network_landing_points lp ON lp.id = rl.landing_id
         WHERE r.source_key = 'OSM' AND r.external_id = 'R-RECONCILE'
         ORDER BY rl.sequence",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(route_landings, vec![("LP-A".to_string(), 0, true)]);

    let third = json!({
        "landing_points": [{
            "external_id": "LP-A",
            "name": "Landing A",
            "scope": "EUROPE",
            "country_code": "PL",
            "lat": 52.2297,
            "lon": 21.0122,
            "precision": "EXACT_PUBLIC",
            "city_ref": "geonames:756135",
            "status": "ACTIVE"
        }],
        "routes": [{
            "external_id": "R-REPLACEMENT",
            "name": "Replacement Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "landings": ["LP-A"],
            "segments": [{
                "external_id": "S-REPLACEMENT",
                "from": {"kind": "city", "ref": "geonames:756135"},
                "to": {"kind": "landing", "ref": "LP-A"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0122, 52.2297], [21.1, 52.3]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let third_bytes = serde_json::to_vec(&third).unwrap();
    let third_summary = import_routes(
        &pool,
        options(
            "OSM",
            RouteImportFormat::Json,
            path,
            "reconcile-v3",
            None,
            false,
        ),
        &third_bytes,
    )
    .await
    .expect("third reconcile import");
    assert_eq!(third_summary.accepted, 1);

    let routes_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active FROM network_routes
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        routes_active,
        vec![
            ("R-RECONCILE".to_string(), false),
            ("R-REPLACEMENT".to_string(), true),
        ]
    );
    let active_segments: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM network_route_segments
         WHERE source_key = 'OSM' AND active ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(active_segments, vec!["S-REPLACEMENT".to_string()]);
    let old_route_active_links: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM network_route_landings rl
         JOIN network_routes r ON r.id = rl.route_id
         WHERE r.source_key = 'OSM' AND r.external_id = 'R-RECONCILE' AND rl.active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_route_active_links, 0);
    let active_lp_a: bool = sqlx::query_scalar(
        "SELECT active FROM network_landing_points
         WHERE source_key = 'OSM' AND external_id = 'LP-A'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(active_lp_a);
}

#[test]
fn cli_help_and_argument_errors_exit_codes() {
    let binary = env!("CARGO_BIN_EXE_network-route-import");
    let help = std::process::Command::new(binary)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    for expected in [
        "--source",
        "--format",
        "--file",
        "--dataset-name",
        "--dry-run",
    ] {
        assert!(stdout.contains(expected), "missing {expected} in help");
    }

    for args in [
        vec![
            "--source",
            "OSM",
            "--format",
            "xml",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec!["--source", "OSM", "--file", "/tmp/x", "--dataset-name", "x"],
    ] {
        let output = std::process::Command::new(binary)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
}

async fn test_database_url(pool: &PgPool) -> String {
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .unwrap();
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let prefix = base
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .expect("DATABASE_URL must contain a database path");
    format!("{prefix}/{database}")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cli_binary_exits_nonzero_on_failure_records_failed_run_and_dry_run_exits_zero(
    pool: PgPool,
) {
    let _cities = seed_cities(&pool).await;
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-route-import");

    let dir = tempfile::tempdir().unwrap();
    let failing_manifest = json!({
        "landing_points": [],
        "routes": [{
            "external_id": "R-CLI-FAIL",
            "name": "CLI Failing Route",
            "route_type": "TERRESTRIAL_FIBER",
            "status": "ACTIVE",
            "owners": ["Owner"],
            "confidence": "MEDIUM",
            "contact_email": "secret@example.test",
            "phone": "+48111222333",
            "raw": {"secret": "secret-raw"},
            "landings": [],
            "segments": [{
                "external_id": "S-CLI-FAIL",
                "from": {"kind": "city", "ref": "geonames:missing"},
                "to": {"kind": "city", "ref": "geonames:756135"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.0], [21.1, 52.1]]
                },
                "geometry_kind": "SOURCE_GEOMETRY",
                "is_approximate": false,
                "confidence": "MEDIUM"
            }]
        }]
    });
    let failing_path = dir.path().join("failing.json");
    std::fs::write(
        &failing_path,
        serde_json::to_vec(&failing_manifest).unwrap(),
    )
    .unwrap();
    let output = std::process::Command::new(binary)
        .args([
            "--source",
            "OSM",
            "--format",
            "json",
            "--file",
            failing_path.to_str().unwrap(),
            "--dataset-name",
            "cli-failure",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown_city"), "{stderr}");
    for forbidden in ["secret@example.test", "+48111222333", "secret-raw"] {
        assert!(!stderr.contains(forbidden));
    }
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 1]);
    let failed: (String, String, String, Option<String>) = sqlx::query_as(
        "SELECT import_kind, status, file_sha256::text, error
         FROM network_import_runs WHERE source_key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(failed.0, "ROUTES");
    assert_eq!(failed.1, "FAILED");
    let failing_bytes = std::fs::read(&failing_path).unwrap();
    assert_eq!(failed.2, sha256_hex(&failing_bytes));
    let error_text = failed.3.unwrap();
    assert!(error_text.contains("unknown_city"));
    assert!(!error_text.contains("secret@example.test"));

    let valid_path = fixture_path("routes_manifest.json");
    let dry_output = std::process::Command::new(binary)
        .args([
            "--source",
            "OPEN_FIBRE_DATA",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        dry_output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry_output.stderr)
    );
    let summary: Value = serde_json::from_slice(&dry_output.stdout).unwrap();
    assert_eq!(summary["accepted"], 1);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(route_table_counts(&pool).await, [0, 0, 0, 0, 1]);
}

#[test]
fn cli_unit_parses_flags() {
    // Covered in the binary module; this test ensures the integration target
    // compiles the binary with the expected name and flags.
    let binary = env!("CARGO_BIN_EXE_network-route-import");
    let output = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
}
