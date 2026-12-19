//! Database tests for the offline network reference import CLI.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test network_refs_import -- --ignored`

use std::path::PathBuf;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_refs::{
    RefImportFormat, RefImportKind, SourceGate, check_source_gate, import_refs,
};

type BoundaryRow = (String, Option<i64>, String, i32, bool, f64, Option<i32>);
type FacilityRow = (
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<i64>,
    bool,
    bool,
);
type CityRow = (
    String,
    String,
    String,
    Option<i32>,
    Option<i16>,
    Option<String>,
    bool,
);

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/network")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_cities" => "SELECT count(*) FROM network_cities",
        "network_city_external_refs" => "SELECT count(*) FROM network_city_external_refs",
        "network_city_boundaries" => "SELECT count(*) FROM network_city_boundaries",
        "network_facilities" => "SELECT count(*) FROM network_facilities",
        "network_operators" => "SELECT count(*) FROM network_operators",
        "network_facility_operators" => "SELECT count(*) FROM network_facility_operators",
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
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

async fn untouched_counts(pool: &PgPool) -> [i64; 5] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "external_sites").await,
        count(pool, "admin_boundaries").await,
        count(pool, "city_centroids").await,
    ]
}

async fn insert_source(pool: &PgPool, key: &str, enabled: bool, status: &str) {
    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence)
         VALUES ($1, $2, 'NETWORK_INFRA', 'Synthetic test licence', 'Synthetic test attribution',
                 $3, 'FREE_NO_KEY', true, 'https://example.invalid/terms', $4,
                 'Synthetic test privacy review', 'WEEKLY', 3600, 2, 86400, 'MEDIUM')",
    )
    .bind(key)
    .bind(format!("{key} test source"))
    .bind(enabled)
    .bind(status)
    .execute(pool)
    .await
    .expect("insert synthetic source");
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

fn assert_no_contact_values(text: &str) {
    for forbidden in [
        "leak@example.invalid",
        "+48 000 000 000",
        "+48 111 111 111",
        "Forbidden Person",
        "person@example.invalid",
        "forbidden@example.invalid",
        "secret-contact",
        "secretcontact",
        "anothersecret",
        "secret@example.invalid",
        "phone",
        "email",
        "contact",
    ] {
        assert!(
            !text.contains(forbidden),
            "contact data leaked: {forbidden}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_boundary_import_creates_multi_polygons_and_matches_cities(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;

    let cities = fixture("cities.geojson");
    let cities_summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::GeoJson,
        &cities,
        "test-cities",
        Some("1.0"),
        false,
    )
    .await
    .expect("cities import");
    assert_eq!(cities_summary.accepted, 2);
    assert_eq!(cities_summary.rejected, 0);
    assert!(cities_summary.errors.is_empty());

    let city_ids: Vec<(String, i64)> =
        sqlx::query_as("SELECT external_id, id FROM network_cities WHERE source_key = 'OSM'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let warszawa_id = city_ids
        .iter()
        .find(|(external_id, _)| external_id == "city-warszawa-test")
        .expect("Warszawa city")
        .1;
    let krakow_id = city_ids
        .iter()
        .find(|(external_id, _)| external_id == "city-krakow-test")
        .expect("Kraków city")
        .1;

    let bytes = fixture("boundaries.geojson");
    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &bytes,
        "test-boundaries",
        Some("2026.1"),
        false,
    )
    .await
    .expect("boundaries import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert!(summary.errors.is_empty());

    let rows: Vec<BoundaryRow> = sqlx::query_as(
        "SELECT external_id, city_id, ST_GeometryType(geom), ST_SRID(geom),
                ST_IsValid(geom), area_km2::float8, population
         FROM network_city_boundaries
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    for (external_id, city_id, geometry_type, srid, is_valid, area, _) in &rows {
        assert_eq!(geometry_type, "ST_MultiPolygon", "{external_id}");
        assert_eq!(*srid, 4326, "{external_id}");
        assert!(*is_valid, "{external_id}");
        assert!(*area > 0.0, "{external_id}");
        assert!(city_id.is_some(), "{external_id} must match a city");
    }
    let by_id = |external_id: &str| {
        rows.iter()
            .find(|row| row.0 == external_id)
            .unwrap_or_else(|| panic!("missing boundary {external_id}"))
    };
    assert_eq!(by_id("osm-boundary-1").1, Some(warszawa_id));
    assert_eq!(by_id("osm-boundary-2").1, Some(krakow_id));
    assert_eq!(by_id("osm-boundary-1").6, Some(100000));
    assert_eq!(by_id("osm-boundary-2").6, Some(50000));

    let details: (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT boundary_type, admin_code, nuts_code, lau_code, teryt_code
             FROM network_city_boundaries
             WHERE source_key = 'OSM' AND external_id = 'osm-boundary-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details.0, "ADMIN");
    assert_eq!(details.1.as_deref(), Some("PL-TST"));
    assert_eq!(details.2.as_deref(), Some("PL91"));
    assert_eq!(details.3.as_deref(), Some("PL-TST-1"));
    assert_eq!(details.4.as_deref(), Some("9999991"));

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
             FROM network_import_runs
             WHERE source_key = 'OSM' AND import_kind = 'BOUNDARIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "BOUNDARIES");
    assert_eq!(run.1, "SUCCEEDED");
    assert_eq!(run.2, "test-boundaries");
    assert_eq!(run.3.as_deref(), Some("2026.1"));
    assert_eq!(run.4, sha256_hex(&bytes));
    assert_eq!(run.5["accepted"], 2);
    assert_eq!(run.5["rejected"], 0);
    assert!(run.6.is_none());

    let summary_json = serde_json::to_string(&summary).unwrap();
    assert_no_contact_values(&summary_json);
    for table in [
        "network_cities",
        "network_city_external_refs",
        "network_city_boundaries",
        "network_import_runs",
    ] {
        assert_no_sensitive_columns(&pool, table).await;
    }

    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn eurostat_gisco_boundary_import_records_source_under_noncommercial_terms(pool: PgPool) {
    let source: (bool, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, license
         FROM source_catalog WHERE key = 'EUROSTAT_GISCO'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert!(source.2.to_ascii_lowercase().contains("non-commercial"));
    assert_eq!(
        check_source_gate(&pool, "EUROSTAT_GISCO").await.unwrap(),
        SourceGate::Approved
    );

    let cities = fixture("cities.geojson");
    let cities_summary = import_refs(
        &pool,
        "EUROSTAT_GISCO",
        RefImportKind::Cities,
        RefImportFormat::GeoJson,
        &cities,
        "gisco-cities",
        None,
        false,
    )
    .await
    .expect("cities import");
    assert_eq!(cities_summary.accepted, 2);

    let bytes = fixture("boundaries.geojson");
    let summary = import_refs(
        &pool,
        "EUROSTAT_GISCO",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &bytes,
        "gisco-boundaries",
        Some("2024"),
        false,
    )
    .await
    .expect("GISCO boundaries import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);

    let rows: Vec<(Option<i64>, String)> = sqlx::query_as(
        "SELECT city_id, boundary_type
         FROM network_city_boundaries
         WHERE source_key = 'EUROSTAT_GISCO'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(city_id, _)| city_id.is_some()));
    assert_eq!(rows[0].1, "ADMIN");
    assert_eq!(rows[1].1, "URBAN_AREA");

    let run: (String, String) = sqlx::query_as(
        "SELECT source_key, status
         FROM network_import_runs
         WHERE source_key = 'EUROSTAT_GISCO' AND import_kind = 'BOUNDARIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "EUROSTAT_GISCO");
    assert_eq!(run.1, "SUCCEEDED");

    let summary_json = serde_json::to_string(&summary).unwrap();
    assert_no_contact_values(&summary_json);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_facility_import_creates_operator_facility_and_presence_without_raw(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;

    let cities = fixture("cities.geojson");
    import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::GeoJson,
        &cities,
        "test-cities",
        None,
        false,
    )
    .await
    .expect("cities import");

    let bytes = fixture("facilities.geojson");
    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &bytes,
        "test-facilities",
        Some("osm-1"),
        false,
    )
    .await
    .expect("facilities import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert!(summary.errors.is_empty());

    let operators: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT external_id, name, operator_type, normalized_name
         FROM network_operators
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        operators,
        vec![
            (
                "name:testcolo-operator".to_string(),
                "TestColo Operator".to_string(),
                "FACILITY_OPERATOR".to_string(),
                "testcolo operator".to_string(),
            ),
            (
                "name:testnet-operator".to_string(),
                "TestNet Operator".to_string(),
                "OTHER".to_string(),
                "testnet operator".to_string(),
            ),
        ]
    );

    let city_ids: Vec<(String, i64)> =
        sqlx::query_as("SELECT external_id, id FROM network_cities WHERE source_key = 'OSM'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let warszawa_id = city_ids
        .iter()
        .find(|(external_id, _)| external_id == "city-warszawa-test")
        .unwrap()
        .1;

    let facilities: Vec<FacilityRow> = sqlx::query_as(
        "SELECT external_id, facility_type, status, location_precision,
                operator_id, city_id, (location IS NOT NULL), active
         FROM network_facilities
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(facilities.len(), 2);
    let first = &facilities[0];
    assert_eq!(first.0, "osm-fac-1");
    assert_eq!(first.1, "DATACENTER");
    assert_eq!(first.2, "ACTIVE");
    assert_eq!(first.3, "EXACT_PUBLIC");
    assert!(first.4.is_some());
    assert_eq!(first.5, Some(warszawa_id));
    assert!(first.6, "Point geometry must store location");
    assert!(first.7);
    let second = &facilities[1];
    assert_eq!(second.0, "osm-fac-2");
    assert_eq!(second.1, "DATACENTER");
    assert_eq!(second.2, "PLANNED");
    assert_eq!(second.3, "CITY");
    assert!(second.4.is_some());
    assert_eq!(
        second.5, None,
        "coordinate-less facility without city_ref must not match by name/country"
    );
    assert!(!second.6, "Missing geometry must leave location NULL");
    assert!(second.7);

    let presence: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT f.external_id, o.external_id, fo.role, fo.active
         FROM network_facility_operators fo
         JOIN network_facilities f ON f.id = fo.facility_id
         JOIN network_operators o ON o.id = fo.operator_id
         WHERE fo.source_key = 'OSM'
         ORDER BY f.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        presence,
        vec![
            (
                "osm-fac-1".to_string(),
                "name:testnet-operator".to_string(),
                "NETWORK".to_string(),
                true,
            ),
            (
                "osm-fac-2".to_string(),
                "name:testcolo-operator".to_string(),
                "NETWORK".to_string(),
                true,
            ),
        ]
    );

    let run: (String, String, Value, Option<String>) = sqlx::query_as(
        "SELECT status, file_sha256::text, record_counts, error
         FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'FACILITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "SUCCEEDED");
    assert_eq!(run.1, sha256_hex(&bytes));
    assert_eq!(run.2["accepted"], 2);
    assert!(run.3.is_none());

    let summary_json = serde_json::to_string(&summary).unwrap();
    assert_no_contact_values(&summary_json);
    for table in [
        "network_operators",
        "network_facilities",
        "network_facility_operators",
        "network_import_runs",
    ] {
        assert_no_sensitive_columns(&pool, table).await;
    }
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wikidata_cities_csv_import_uses_allowlisted_fields_only(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone,city_ref,email,phone,contact\n",
        "wd-1,Warszawa Testowa,PL,52.25,21.05,100000,2024,Europe/Warsaw,,leak@example.invalid,+48 000 000 000,secret-contact\n",
        "wd-2,Kraków Testowy,PL,50.05,19.95,50000,2023,Europe/Warsaw,,secret@example.invalid,+48 111 111 111,anothersecret\n",
        "wd-bad,Bad Country,ZZ,50.0,20.0,,,,,,secret-contact\n"
    );
    let bytes = csv.as_bytes();

    let summary = import_refs(
        &pool,
        "WIKIDATA",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        bytes,
        "wikidata-cities",
        Some("2026-12-18"),
        false,
    )
    .await
    .expect("Wikidata CSV import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 1);
    assert_eq!(summary.errors.len(), 1);
    assert_eq!(summary.errors[0].code, "invalid_country_code");
    assert_eq!(summary.errors[0].row, Some(4));

    let rows: Vec<CityRow> = sqlx::query_as(
        "SELECT external_id, name, country_code::text, population, population_year,
                    timezone, active
             FROM network_cities
             WHERE source_key = 'WIKIDATA'
             ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "wd-1".to_string(),
                "Warszawa Testowa".to_string(),
                "PL".to_string(),
                Some(100000),
                Some(2024),
                Some("Europe/Warsaw".to_string()),
                true,
            ),
            (
                "wd-2".to_string(),
                "Kraków Testowy".to_string(),
                "PL".to_string(),
                Some(50000),
                Some(2023),
                Some("Europe/Warsaw".to_string()),
                true,
            ),
        ]
    );

    let refs: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT external_id, ref_type, matched_by, active
         FROM network_city_external_refs
         WHERE source_key = 'WIKIDATA'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![
            (
                "wd-1".to_string(),
                "CITY".to_string(),
                "PRIMARY".to_string(),
                true,
            ),
            (
                "wd-2".to_string(),
                "CITY".to_string(),
                "PRIMARY".to_string(),
                true,
            ),
        ]
    );

    let run: (String, String, Value, Option<String>, String) = sqlx::query_as(
        "SELECT import_kind, status, record_counts, error, file_sha256::text
         FROM network_import_runs
         WHERE source_key = 'WIKIDATA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "CITIES");
    assert_eq!(run.1, "SUCCEEDED");
    assert_eq!(run.2["accepted"], 2);
    assert_eq!(run.2["rejected"], 1);
    assert!(run.3.is_none());
    assert_eq!(run.4, sha256_hex(bytes));

    let summary_json = serde_json::to_string(&summary).unwrap();
    assert_no_contact_values(&summary_json);
    for table in [
        "network_cities",
        "network_city_external_refs",
        "network_import_runs",
    ] {
        assert_no_sensitive_columns(&pool, table).await;
    }
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_and_disabled_source_allows_dry_run_but_blocks_import(pool: PgPool) {
    insert_source(&pool, "TEST_PENDING", false, "pending").await;
    assert_eq!(
        check_source_gate(&pool, "TEST_PENDING").await.unwrap(),
        SourceGate::Disabled
    );
    assert_eq!(
        check_source_gate(&pool, "NO_SUCH_SOURCE").await.unwrap(),
        SourceGate::NotFound
    );

    insert_source(&pool, "TEST_PENDING_ENABLED", true, "pending").await;
    assert_eq!(
        check_source_gate(&pool, "TEST_PENDING_ENABLED")
            .await
            .unwrap(),
        SourceGate::Pending
    );

    insert_source(&pool, "TEST_REJECTED", true, "rejected").await;
    assert_eq!(
        check_source_gate(&pool, "TEST_REJECTED").await.unwrap(),
        SourceGate::Rejected
    );

    let boundaries = fixture("boundaries.geojson");
    let dry = import_refs(
        &pool,
        "TEST_PENDING",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundaries,
        "pending-dry",
        None,
        true,
    )
    .await
    .expect("dry run is allowed for pending/disabled");
    assert_eq!(dry.accepted, 2);
    assert_eq!(dry.rejected, 0);
    assert_eq!(dry.skipped, 0);
    assert_eq!(dry.deactivated, 0);
    assert!(dry.errors.is_empty());
    for table in [
        "network_cities",
        "network_city_external_refs",
        "network_city_boundaries",
        "network_facilities",
        "network_operators",
        "network_facility_operators",
        "network_import_runs",
    ] {
        assert_eq!(count(&pool, table).await, 0, "dry run wrote to {table}");
    }

    for (key, kind, bytes) in [
        (
            "TEST_PENDING",
            RefImportKind::Boundaries,
            boundaries.as_slice(),
        ),
        (
            "TEST_PENDING_ENABLED",
            RefImportKind::Facilities,
            fixture("facilities.geojson").as_slice(),
        ),
        (
            "TEST_REJECTED",
            RefImportKind::Cities,
            fixture("cities.geojson").as_slice(),
        ),
    ] {
        let error = import_refs(
            &pool,
            key,
            kind,
            RefImportFormat::GeoJson,
            bytes,
            "blocked-import",
            None,
            false,
        )
        .await
        .expect_err("non-dry import must be blocked");
        assert_eq!(error.to_string(), format!("source gate blocked: {key}"));
    }

    for table in [
        "network_cities",
        "network_city_external_refs",
        "network_city_boundaries",
        "network_facilities",
        "network_operators",
        "network_facility_operators",
        "network_import_runs",
    ] {
        assert_eq!(
            count(&pool, table).await,
            0,
            "blocked import wrote to {table}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn consent_required_source_is_pending_until_reference_and_date_are_recorded(pool: PgPool) {
    // The DB check constraint normally prevents an approved consent-required
    // source without evidence; inject the gate test row explicitly.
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
         VALUES ('TEST_CONSENT', 'Test Consent Source', 'NETWORK_INFRA',
                 'Synthetic licence', 'Synthetic attribution', true, 'FREE_NO_KEY', true,
                 'https://example.invalid/terms', 'approved', 'Synthetic privacy review',
                 'WEEKLY', 3600, 2, 86400, 'MEDIUM', true, NULL, NULL)",
    )
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(
        check_source_gate(&pool, "TEST_CONSENT").await.unwrap(),
        SourceGate::Pending
    );

    let boundaries = fixture("boundaries.geojson");
    let error = import_refs(
        &pool,
        "TEST_CONSENT",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundaries,
        "consent-blocked",
        None,
        false,
    )
    .await
    .expect_err("consent-required source without evidence is blocked");
    assert_eq!(error.to_string(), "source gate blocked: TEST_CONSENT");
    assert_eq!(count(&pool, "network_city_boundaries").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    sqlx::query(
        "UPDATE source_catalog
         SET consent_reference = 'CONSENT-2026-12-18', consent_date = DATE '2026-12-18'
         WHERE key = 'TEST_CONSENT'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_source_gate(&pool, "TEST_CONSENT").await.unwrap(),
        SourceGate::Approved
    );

    let summary = import_refs(
        &pool,
        "TEST_CONSENT",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundaries,
        "consent-approved",
        None,
        false,
    )
    .await
    .expect("approved source with consent evidence imports");
    assert_eq!(summary.accepted, 2);
    assert_eq!(count(&pool, "network_city_boundaries").await, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn second_import_soft_deletes_missing_boundaries_and_facilities(pool: PgPool) {
    let cities = fixture("cities.geojson");
    import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::GeoJson,
        &cities,
        "test-cities",
        None,
        false,
    )
    .await
    .expect("cities import");

    let boundaries = fixture("boundaries.geojson");
    let first = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundaries,
        "boundaries-v1",
        Some("1"),
        false,
    )
    .await
    .expect("first boundaries import");
    assert_eq!(first.accepted, 2);
    assert_eq!(first.deactivated, 0);

    let mut boundary_json: Value = serde_json::from_slice(&boundaries).unwrap();
    let first_feature = boundary_json["features"][0].clone();
    boundary_json["features"] = Value::Array(vec![first_feature]);
    let subset = serde_json::to_vec(&boundary_json).unwrap();

    let second = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &subset,
        "boundaries-v2",
        Some("2"),
        false,
    )
    .await
    .expect("second boundaries import");
    assert_eq!(second.accepted, 1);
    assert_eq!(second.deactivated, 1);

    let boundary_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active
         FROM network_city_boundaries
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        boundary_active,
        vec![
            ("osm-boundary-1".to_string(), true),
            ("osm-boundary-2".to_string(), false),
        ]
    );
    let boundary_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'BOUNDARIES' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(boundary_runs, 2);

    let facilities = fixture("facilities.geojson");
    let first = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &facilities,
        "facilities-v1",
        Some("1"),
        false,
    )
    .await
    .expect("first facilities import");
    assert_eq!(first.accepted, 2);
    assert_eq!(first.deactivated, 0);

    let mut facility_json: Value = serde_json::from_slice(&facilities).unwrap();
    let first_feature = facility_json["features"][0].clone();
    facility_json["features"] = Value::Array(vec![first_feature]);
    let subset = serde_json::to_vec(&facility_json).unwrap();

    let second = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &subset,
        "facilities-v2",
        Some("2"),
        false,
    )
    .await
    .expect("second facilities import");
    assert_eq!(second.accepted, 1);
    assert_eq!(second.deactivated, 1);

    let facility_active: Vec<(String, bool)> = sqlx::query_as(
        "SELECT external_id, active
         FROM network_facilities
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        facility_active,
        vec![
            ("osm-fac-1".to_string(), true),
            ("osm-fac-2".to_string(), false),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_geometry_is_rejected_and_never_saved(pool: PgPool) {
    let boundaries = fixture("boundaries.geojson");
    let mut collection: Value = serde_json::from_slice(&boundaries).unwrap();
    let mut features = collection["features"].as_array().unwrap().clone();
    features.push(json!({
        "type": "Feature",
        "geometry": {
            "type": "Polygon",
            "coordinates": [[
                [21.0, 52.0], [21.2, 52.2], [21.2, 52.0], [21.0, 52.2], [21.0, 52.0]
            ]]
        },
        "properties": {
            "external_id": "invalid-bowtie",
            "name": "Invalid Geometry",
            "boundary_type": "ADMIN",
            "country_code": "PL"
        }
    }));
    collection["features"] = Value::Array(features);
    let bytes = serde_json::to_vec(&collection).unwrap();

    let dry = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &bytes,
        "invalid-geom-dry",
        None,
        true,
    )
    .await
    .expect("dry run validates geometry");
    assert_eq!(dry.accepted, 2);
    assert_eq!(dry.rejected, 1);
    assert_eq!(dry.errors.len(), 1);
    assert_eq!(dry.errors[0].code, "invalid_geometry");
    assert_eq!(count(&pool, "network_city_boundaries").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &bytes,
        "invalid-geom",
        None,
        false,
    )
    .await
    .expect("row-level geometry rejection does not fail the run");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 1);
    assert_eq!(summary.errors[0].code, "invalid_geometry");

    let saved: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM network_city_boundaries
         WHERE source_key = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        saved,
        vec!["osm-boundary-1".to_string(), "osm-boundary-2".to_string()]
    );

    let run: (String, Value) = sqlx::query_as(
        "SELECT status, record_counts
         FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'BOUNDARIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "SUCCEEDED");
    assert_eq!(run.1["accepted"], 2);
    assert_eq!(run.1["rejected"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_rows_are_skipped_and_failed_run_is_sanitized(pool: PgPool) {
    let csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "wd-dup,First City,PL,52.0,21.0,1000,2024,Europe/Warsaw\n",
        "wd-dup,Duplicate City,PL,52.0,21.0,1000,2024,Europe/Warsaw\n"
    );
    let summary = import_refs(
        &pool,
        "WIKIDATA",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        csv.as_bytes(),
        "wikidata-duplicates",
        None,
        false,
    )
    .await
    .expect("duplicate import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.skipped, 1);
    assert_eq!(summary.rejected, 0);
    assert_eq!(count(&pool, "network_cities").await, 1);

    let bytes = fixture("boundaries.geojson");
    worker_runtime::network_refs::record_failed_run(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        &bytes,
        "failed-boundaries",
        Some("v1"),
        "line one\nline two\tend",
    )
    .await
    .expect("failed run recorded");

    let run: (String, String, String, String, Value) = sqlx::query_as(
        "SELECT status, import_kind, dataset_name, file_sha256::text, record_counts
         FROM network_import_runs
         WHERE source_key = 'OSM' AND status = 'FAILED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "FAILED");
    assert_eq!(run.1, "BOUNDARIES");
    assert_eq!(run.2, "failed-boundaries");
    assert_eq!(run.3, sha256_hex(&bytes));
    assert!(run.4.as_object().is_some());

    let error: Option<String> = sqlx::query_scalar(
        "SELECT error FROM network_import_runs
         WHERE source_key = 'OSM' AND status = 'FAILED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(error.as_deref(), Some("line one line two end"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facilities_and_boundaries_match_by_distance_name_and_city_key(pool: PgPool) {
    let cities = fixture("cities.geojson");
    import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::GeoJson,
        &cities,
        "match-cities",
        None,
        false,
    )
    .await
    .expect("cities import");

    let city_ids: Vec<(String, i64)> =
        sqlx::query_as("SELECT external_id, id FROM network_cities WHERE source_key = 'OSM'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let warszawa = city_ids
        .iter()
        .find(|(external_id, _)| external_id == "city-warszawa-test")
        .unwrap()
        .1;
    let krakow = city_ids
        .iter()
        .find(|(external_id, _)| external_id == "city-krakow-test")
        .unwrap()
        .1;
    let krakow_key: String = sqlx::query_scalar(
        "SELECT city_key FROM network_cities WHERE source_key = 'OSM' AND external_id = 'city-krakow-test'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let facilities = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "geometry": {"type": "Point", "coordinates": [21.02, 52.26]},
            "properties": {
                "external_id": "fac-distance",
                "name": "Distance Matched Facility",
                "country_code": "PL",
                "facility_type": "DATACENTER",
                "status": "ACTIVE",
                "location_precision": "EXACT_PUBLIC",
                "city_name": "Warszawa Testowa"
            }
        }]
    }))
    .unwrap();
    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &facilities,
        "facility-distance",
        None,
        false,
    )
    .await
    .expect("facility import");
    assert_eq!(summary.accepted, 1);
    let matched_city: Option<i64> = sqlx::query_scalar(
        "SELECT city_id FROM network_facilities WHERE source_key = 'OSM' AND external_id = 'fac-distance'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(matched_city, Some(warszawa));

    let boundaries = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [19.94, 50.04], [19.96, 50.04], [19.96, 50.06], [19.94, 50.06], [19.94, 50.04]
                ]]
            },
            "properties": {
                "external_id": "boundary-city-key",
                "name": "Unrelated Label",
                "boundary_type": "ADMIN",
                "country_code": "PL",
                "city_ref": krakow_key
            }
        }]
    }))
    .unwrap();
    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundaries,
        "boundary-city-key",
        None,
        false,
    )
    .await
    .expect("boundary import");
    assert_eq!(summary.accepted, 1);
    let matched_city: Option<i64> = sqlx::query_scalar(
        "SELECT city_id FROM network_city_boundaries
         WHERE source_key = 'OSM' AND external_id = 'boundary-city-key'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(matched_city, Some(krakow));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_import_resolves_cross_source_collisions_with_matched_by(pool: PgPool) {
    let geonames_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "geonames-1,Warszawa Testowa,PL,52.25,21.05,100000,2024,Europe/Warsaw\n"
    );
    let first = import_refs(
        &pool,
        "GEONAMES",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        geonames_csv.as_bytes(),
        "geonames-cities",
        None,
        false,
    )
    .await
    .expect("GeoNames city import");
    assert_eq!(first.accepted, 1);
    assert_eq!(first.cities_created, 1);
    assert_eq!(first.cities_resolved, 0);
    assert_eq!(first.city_conflicts, 0);

    let canonical_id: i64 = sqlx::query_scalar("SELECT id FROM network_cities")
        .fetch_one(&pool)
        .await
        .unwrap();
    let refs: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT source_key, ref_type, external_id, matched_by, city_id
         FROM network_city_external_refs
         ORDER BY source_key, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![(
            "GEONAMES".to_string(),
            "CITY".to_string(),
            "geonames-1".to_string(),
            "PRIMARY".to_string(),
            canonical_id,
        )]
    );

    let wikidata_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone,city_ref\n",
        "wd-collision,Warszawa Testowa,PL,52.26,21.06,98000,2023,Europe/Warsaw,\n",
        "wd-explicit-ref,Other Label,PL,55.0,20.0,10,2020,Europe/Warsaw,geonames-1\n"
    );
    let second = import_refs(
        &pool,
        "WIKIDATA",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        wikidata_csv.as_bytes(),
        "wikidata-cities",
        Some("2026-12-19"),
        false,
    )
    .await
    .expect("Wikidata colliding city import");
    assert_eq!(second.accepted, 2);
    assert_eq!(second.cities_created, 0);
    assert_eq!(second.cities_resolved, 2);
    assert_eq!(second.city_conflicts, 0);
    assert_eq!(count(&pool, "network_cities").await, 1);

    let canonical: (String, String) =
        sqlx::query_as("SELECT source_key, external_id FROM network_cities")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        canonical,
        ("GEONAMES".to_string(), "geonames-1".to_string())
    );

    let refs: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT source_key, external_id, ref_type, matched_by, city_id
         FROM network_city_external_refs
         ORDER BY source_key, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![
            (
                "GEONAMES".to_string(),
                "geonames-1".to_string(),
                "CITY".to_string(),
                "PRIMARY".to_string(),
                canonical_id,
            ),
            (
                "WIKIDATA".to_string(),
                "wd-collision".to_string(),
                "CITY".to_string(),
                "NAME_DISTANCE".to_string(),
                canonical_id,
            ),
            (
                "WIKIDATA".to_string(),
                "wd-explicit-ref".to_string(),
                "CITY".to_string(),
                "PRIMARY".to_string(),
                canonical_id,
            ),
        ]
    );

    let run: (Value, Option<String>) = sqlx::query_as(
        "SELECT record_counts, error
         FROM network_import_runs
         WHERE source_key = 'WIKIDATA' AND import_kind = 'CITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0["cities_resolved"], 2);
    assert_eq!(run.0["cities_created"], 0);
    assert_eq!(run.0["city_conflicts"], 0);
    assert!(run.1.is_none());

    let osm_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "osm-collision,Warszawa Testowa,PL,52.25,21.05,100000,2024,Europe/Warsaw\n"
    );
    let third = import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        osm_csv.as_bytes(),
        "osm-cities",
        None,
        false,
    )
    .await
    .expect("OSM colliding city import");
    assert_eq!(third.accepted, 1);
    assert_eq!(third.cities_resolved, 1);
    assert_eq!(third.city_conflicts, 0);
    assert_eq!(count(&pool, "network_cities").await, 1);
    let osm_ref: (String, i64) = sqlx::query_as(
        "SELECT matched_by, city_id FROM network_city_external_refs
         WHERE source_key = 'OSM' AND ref_type = 'CITY' AND external_id = 'osm-collision'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(osm_ref, ("NAME_DISTANCE".to_string(), canonical_id));

    let far_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "wd-far,Warszawa Testowa,PL,52.6,21.05,1000,2020,Europe/Warsaw\n"
    );
    let far = import_refs(
        &pool,
        "WIKIDATA",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        far_csv.as_bytes(),
        "wikidata-far",
        None,
        false,
    )
    .await
    .expect("far city import");
    assert_eq!(far.accepted, 1);
    assert_eq!(far.cities_created, 1);
    assert_eq!(far.cities_resolved, 0);
    assert_eq!(far.city_conflicts, 0);

    let different_name_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "osm-other,Inna Nazwa,PL,52.25,21.05,1000,2020,Europe/Warsaw\n"
    );
    let other = import_refs(
        &pool,
        "OSM",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        different_name_csv.as_bytes(),
        "osm-other",
        None,
        false,
    )
    .await
    .expect("different-name city import");
    assert_eq!(other.accepted, 1);
    assert_eq!(other.cities_created, 1);
    assert_eq!(other.cities_resolved, 0);
    assert_eq!(other.city_conflicts, 0);
    assert_eq!(count(&pool, "network_cities").await, 3);

    let own_refs: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT source_key, external_id, matched_by, ref_type
         FROM network_city_external_refs
         WHERE external_id IN ('wd-far', 'osm-other')
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        own_refs,
        vec![
            (
                "OSM".to_string(),
                "osm-other".to_string(),
                "PRIMARY".to_string(),
                "CITY".to_string(),
            ),
            (
                "WIKIDATA".to_string(),
                "wd-far".to_string(),
                "PRIMARY".to_string(),
                "CITY".to_string(),
            ),
        ]
    );

    for summary in [&first, &second, &third, &far, &other] {
        let json = serde_json::to_string(summary).unwrap();
        assert_no_contact_values(&json);
    }
    for table in [
        "network_cities",
        "network_city_external_refs",
        "network_import_runs",
    ] {
        assert_no_sensitive_columns(&pool, table).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ambiguous_city_candidates_report_conflicts_without_guessing(pool: PgPool) {
    sqlx::query(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location,
              source_key, external_id, fetched_at, active)
         VALUES
             ('PL', 'seed:amb-1', 'Ambiguous City', rf_unaccent(lower('Ambiguous City')),
              ST_SetSRID(ST_MakePoint(21.05, 52.25), 4326)::geography,
              'GEONAMES', 'seed-amb-1', now(), true),
             ('PL', 'seed:amb-2', 'Ambiguous City', rf_unaccent(lower('Ambiguous City')),
              ST_SetSRID(ST_MakePoint(21.06, 52.25), 4326)::geography,
              'WIKIDATA', 'seed-amb-2', now(), true)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "wd-amb,Ambiguous City,PL,52.25,21.055,1000,2024,Europe/Warsaw\n"
    );
    let city_summary = import_refs(
        &pool,
        "WIKIDATA",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        csv.as_bytes(),
        "ambiguous-city",
        None,
        false,
    )
    .await
    .expect("ambiguous city import");
    assert_eq!(city_summary.accepted, 1);
    assert_eq!(city_summary.cities_created, 1);
    assert_eq!(city_summary.cities_resolved, 0);
    assert_eq!(city_summary.city_conflicts, 1);
    assert_eq!(count(&pool, "network_cities").await, 3);
    let new_city: (String, String, String) = sqlx::query_as(
        "SELECT c.source_key, r.matched_by, r.ref_type
         FROM network_cities c
         JOIN network_city_external_refs r ON r.city_id = c.id
         WHERE c.source_key = 'WIKIDATA' AND c.external_id = 'wd-amb'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        new_city,
        (
            "WIKIDATA".to_string(),
            "PRIMARY".to_string(),
            "CITY".to_string()
        )
    );
    let run_counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'WIKIDATA' AND import_kind = 'CITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run_counts["city_conflicts"], 1);
    assert_eq!(run_counts["cities_created"], 1);

    let boundary_bytes = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [21.04, 52.24], [21.08, 52.24], [21.08, 52.26], [21.04, 52.26], [21.04, 52.24]
                ]]
            },
            "properties": {
                "external_id": "ambiguous-boundary",
                "name": "Ambiguous City",
                "boundary_type": "ADMIN",
                "country_code": "PL"
            }
        }]
    }))
    .unwrap();
    let boundary_summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundary_bytes,
        "ambiguous-boundary",
        None,
        false,
    )
    .await
    .expect("ambiguous boundary import");
    assert_eq!(boundary_summary.accepted, 1);
    assert_eq!(boundary_summary.cities_resolved, 0);
    assert_eq!(boundary_summary.city_conflicts, 1);
    let boundary_city: Option<i64> = sqlx::query_scalar(
        "SELECT city_id FROM network_city_boundaries
         WHERE source_key = 'OSM' AND external_id = 'ambiguous-boundary'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(boundary_city, None);
    let boundary_refs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_city_external_refs
         WHERE source_key = 'OSM' AND external_id = 'ambiguous-boundary'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(boundary_refs, 0);

    let facility_bytes = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "geometry": {"type": "Point", "coordinates": [21.05, 52.25]},
            "properties": {
                "external_id": "ambiguous-facility",
                "name": "Ambiguous Facility",
                "country_code": "PL",
                "facility_type": "OTHER",
                "status": "ACTIVE",
                "location_precision": "EXACT_PUBLIC",
                "city_name": "Ambiguous City"
            }
        }]
    }))
    .unwrap();
    let facility_summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &facility_bytes,
        "ambiguous-facility",
        None,
        false,
    )
    .await
    .expect("ambiguous facility import");
    assert_eq!(facility_summary.accepted, 1);
    assert_eq!(facility_summary.cities_resolved, 0);
    assert_eq!(facility_summary.city_conflicts, 1);
    let facility_city: Option<i64> = sqlx::query_scalar(
        "SELECT city_id FROM network_facilities
         WHERE source_key = 'OSM' AND external_id = 'ambiguous-facility'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(facility_city, None);

    let facility_run: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'FACILITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(facility_run["city_conflicts"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn boundary_and_facility_links_record_matched_by_and_boundary_refs(pool: PgPool) {
    let geonames_csv = concat!(
        "external_id,name,country_code,latitude,longitude,population,population_year,timezone\n",
        "PL-ADMIN-99,Admin Seed City,PL,50.0,20.0,1000,2024,Europe/Warsaw\n",
        "geonames-warszawa,Warszawa Testowa,PL,52.25,21.05,100000,2024,Europe/Warsaw\n"
    );
    import_refs(
        &pool,
        "GEONAMES",
        RefImportKind::Cities,
        RefImportFormat::Csv,
        geonames_csv.as_bytes(),
        "geonames-links",
        None,
        false,
    )
    .await
    .expect("GeoNames seed cities");
    let cities: Vec<(String, i64)> =
        sqlx::query_as("SELECT external_id, id FROM network_cities WHERE source_key = 'GEONAMES'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let admin_city = cities
        .iter()
        .find(|(external_id, _)| external_id == "PL-ADMIN-99")
        .unwrap()
        .1;
    let warszawa_city = cities
        .iter()
        .find(|(external_id, _)| external_id == "geonames-warszawa")
        .unwrap()
        .1;

    let boundary_bytes = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [19.99, 49.99], [20.01, 49.99], [20.01, 50.01], [19.99, 50.01], [19.99, 49.99]
                    ]]
                },
                "properties": {
                    "external_id": "b-admin",
                    "name": "Different Label",
                    "boundary_type": "ADMIN",
                    "country_code": "PL",
                    "admin_code": "PL-ADMIN-99"
                }
            },
            {
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [30.0, 55.0], [30.02, 55.0], [30.02, 55.02], [30.0, 55.02], [30.0, 55.0]
                    ]]
                },
                "properties": {
                    "external_id": "b-ref",
                    "name": "Ref Label",
                    "boundary_type": "URBAN_AREA",
                    "country_code": "PL",
                    "city_ref": "geonames-warszawa"
                }
            },
            {
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [21.04, 52.24], [21.06, 52.24], [21.06, 52.26], [21.04, 52.26], [21.04, 52.24]
                    ]]
                },
                "properties": {
                    "external_id": "b-name",
                    "name": "Warszawa Testowa",
                    "boundary_type": "METRO",
                    "country_code": "PL"
                }
            }
        ]
    }))
    .unwrap();
    let boundary_summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Boundaries,
        RefImportFormat::GeoJson,
        &boundary_bytes,
        "osm-links-boundaries",
        None,
        false,
    )
    .await
    .expect("boundary links import");
    assert_eq!(boundary_summary.accepted, 3);
    assert_eq!(boundary_summary.cities_resolved, 3);
    assert_eq!(boundary_summary.city_conflicts, 0);

    let boundary_links: Vec<(String, i64, String, String, String)> = sqlx::query_as(
        "SELECT b.external_id, b.city_id, r.ref_type, r.matched_by, r.confidence
         FROM network_city_boundaries b
         JOIN network_city_external_refs r
           ON r.city_id = b.city_id
          AND r.source_key = b.source_key
          AND r.external_id = b.external_id
          AND r.ref_type IN ('BOUNDARY', 'URBAN_AREA')
         WHERE b.source_key = 'OSM'
         ORDER BY b.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        boundary_links,
        vec![
            (
                "b-admin".to_string(),
                admin_city,
                "BOUNDARY".to_string(),
                "ADMIN_CODE".to_string(),
                "HIGH".to_string(),
            ),
            (
                "b-name".to_string(),
                warszawa_city,
                "BOUNDARY".to_string(),
                "NAME_DISTANCE".to_string(),
                "MEDIUM".to_string(),
            ),
            (
                "b-ref".to_string(),
                warszawa_city,
                "URBAN_AREA".to_string(),
                "PRIMARY".to_string(),
                "HIGH".to_string(),
            ),
        ]
    );
    let boundary_run: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'BOUNDARIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(boundary_run["cities_resolved"], 3);
    assert_eq!(boundary_run["city_conflicts"], 0);

    let facility_bytes = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "geometry": null,
                "properties": {
                    "external_id": "f-ref",
                    "name": "Ref Facility",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "CITY",
                    "city_ref": "geonames-warszawa"
                }
            },
            {
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.05, 52.25]},
                "properties": {
                    "external_id": "f-distance",
                    "name": "Distance Facility",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "EXACT_PUBLIC",
                    "city_name": "Warszawa Testowa"
                }
            },
            {
                "type": "Feature",
                "geometry": null,
                "properties": {
                    "external_id": "f-name-only",
                    "name": "Name Only Facility",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "CITY",
                    "city_name": "Warszawa Testowa"
                }
            },
            {
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.05, 52.6]},
                "properties": {
                    "external_id": "f-far",
                    "name": "Far Facility",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "EXACT_PUBLIC",
                    "city_name": "Warszawa Testowa"
                }
            }
        ]
    }))
    .unwrap();
    let facility_summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &facility_bytes,
        "osm-links-facilities",
        None,
        false,
    )
    .await
    .expect("facility links import");
    assert_eq!(facility_summary.accepted, 4);
    assert_eq!(facility_summary.cities_resolved, 2);
    assert_eq!(facility_summary.city_conflicts, 0);

    let facility_cities: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT external_id, city_id
         FROM network_facilities
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        facility_cities,
        vec![
            ("f-distance".to_string(), Some(warszawa_city)),
            ("f-far".to_string(), None),
            ("f-name-only".to_string(), None),
            ("f-ref".to_string(), Some(warszawa_city)),
        ]
    );
    let facility_run: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'FACILITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(facility_run["cities_resolved"], 2);
    assert_eq!(facility_run["city_conflicts"], 0);
    assert_eq!(facility_run["city_match_primary"], 1);
    assert_eq!(facility_run["city_match_name_distance"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_location_precision_inconsistency_is_rejected_and_not_saved(pool: PgPool) {
    let bytes = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "geometry": null,
                "properties": {
                    "external_id": "bad-exact",
                    "name": "Bad Exact",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "EXACT_PUBLIC"
                }
            },
            {
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.0, 52.0]},
                "properties": {
                    "external_id": "bad-city",
                    "name": "Bad City Precision",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "CITY"
                }
            },
            {
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.0, 52.0]},
                "properties": {
                    "external_id": "ok-exact",
                    "name": "Good Exact",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "EXACT_PUBLIC",
                    "email": "leak@example.invalid"
                }
            },
            {
                "type": "Feature",
                "geometry": null,
                "properties": {
                    "external_id": "ok-city",
                    "name": "Good City Precision",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "CITY",
                    "phone": "+48 000 000 000"
                }
            }
        ]
    }))
    .unwrap();
    let summary = import_refs(
        &pool,
        "OSM",
        RefImportKind::Facilities,
        RefImportFormat::GeoJson,
        &bytes,
        "precision-check",
        None,
        false,
    )
    .await
    .expect("precision import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 2);
    assert_eq!(summary.errors.len(), 2);
    assert_eq!(summary.errors[0].code, "invalid_location_precision");
    assert_eq!(summary.errors[0].row, Some(1));
    assert_eq!(summary.errors[1].code, "invalid_location_precision");
    assert_eq!(summary.errors[1].row, Some(2));
    assert_no_contact_values(&serde_json::to_string(&summary).unwrap());

    let saved: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT external_id, location_precision, (location IS NOT NULL)
         FROM network_facilities
         WHERE source_key = 'OSM'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        saved,
        vec![
            ("ok-city".to_string(), "CITY".to_string(), false),
            ("ok-exact".to_string(), "EXACT_PUBLIC".to_string(), true),
        ]
    );
    let run: (String, Value, Option<String>) = sqlx::query_as(
        "SELECT status, record_counts, error
         FROM network_import_runs
         WHERE source_key = 'OSM' AND import_kind = 'FACILITIES'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "SUCCEEDED");
    assert_eq!(run.1["accepted"], 2);
    assert_eq!(run.1["rejected"], 2);
    assert!(run.2.is_none());
}
