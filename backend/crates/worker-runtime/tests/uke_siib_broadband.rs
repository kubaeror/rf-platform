//! Parser and database tests for the archival SIIS 2020 broadband node adapter.

use std::io::Cursor;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use worker_runtime::sources::uke_siib_broadband::{BroadbandSite, for_each_node_csv, upsert};

const HEADERS: [&str; 19] = [
    "id",
    "name",
    "users_entity_id",
    "users_entity_id_name",
    "owner_type",
    "voivodeship_code_value",
    "voivodeship_name",
    "county_code_value",
    "county_name",
    "municipality_code_value",
    "municipality_name",
    "city_code_value",
    "city_name",
    "street_code_value",
    "street_name",
    "house_no",
    "postal_code",
    "latitude",
    "longitude",
];

/// Builds a full 19-column row, overriding only the named columns.
fn row(overrides: &[(&str, &str)]) -> Vec<String> {
    let mut values = vec![String::new(); HEADERS.len()];
    for (name, value) in overrides {
        let index = HEADERS
            .iter()
            .position(|header| header == name)
            .unwrap_or_else(|| panic!("unknown fixture column {name}"));
        values[index] = (*value).to_string();
    }
    values
}

/// Writes the exact 2020 node header followed by the supplied rows.
fn csv(rows: &[Vec<String>]) -> Vec<u8> {
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer.write_record(HEADERS).unwrap();
    for values in rows {
        assert_eq!(values.len(), HEADERS.len());
        writer.write_record(values).unwrap();
    }
    writer.into_inner().unwrap()
}

fn fixture() -> Vec<u8> {
    csv(&[
        row(&[
            ("id", "000123"),
            ("name", "Węzeł Warszawa Centrum"),
            ("users_entity_id", "00042"),
            ("users_entity_id_name", "Orange Polska S.A."),
            ("owner_type", "WĘZEŁ"),
            ("voivodeship_code_value", "14"),
            ("voivodeship_name", "MAZOWIECKIE"),
            ("county_code_value", "1465"),
            ("county_name", "Warszawa"),
            ("municipality_code_value", "146501"),
            ("municipality_name", "Warszawa"),
            ("city_code_value", "0918123"),
            ("city_name", "Warszawa"),
            ("street_code_value", "12345"),
            ("street_name", "ul. Marszałkowska"),
            ("house_no", "01"),
            ("postal_code", "00-001"),
            ("latitude", "52.2297"),
            ("longitude", "21.0122"),
        ]),
        row(&[
            ("id", "456"),
            ("name", "Punkt bez współrzędnych"),
            ("owner_type", "PUNKT"),
            ("voivodeship_code_value", "12"),
            ("voivodeship_name", "MAŁOPOLSKIE"),
        ]),
        row(&[
            ("id", "000007"),
            ("users_entity_id", "0"),
            ("voivodeship_code_value", "02"),
            ("voivodeship_name", "MAŁOPOLSKIE"),
            ("county_code_value", "0201"),
            ("municipality_code_value", "020101"),
            ("city_code_value", "0001234"),
            ("street_code_value", "00099"),
            ("latitude", "51.1079"),
            ("longitude", "17.0385"),
        ]),
    ])
}

#[test]
fn parses_node_csv_and_keeps_codes_as_text() {
    let mut sites = Vec::new();
    for_each_node_csv(Cursor::new(fixture()), |site| {
        sites.push(site);
        Ok(())
    })
    .unwrap();

    assert_eq!(sites.len(), 3);

    let site = &sites[0];
    assert_eq!(site.external_id, "000123");
    assert_eq!(site.operator_id.as_deref(), Some("00042"));
    assert_eq!(site.operator_name.as_deref(), Some("Orange Polska S.A."));
    assert_eq!(site.name.as_deref(), Some("Węzeł Warszawa Centrum"));
    assert_eq!(site.node_type.as_deref(), Some("WĘZEŁ"));
    assert_eq!(site.voivodeship.as_deref(), Some("MAZOWIECKIE"));
    assert_eq!(site.county.as_deref(), Some("Warszawa"));
    assert_eq!(site.municipality.as_deref(), Some("Warszawa"));
    assert_eq!(site.city.as_deref(), Some("Warszawa"));
    assert_eq!(site.street.as_deref(), Some("ul. Marszałkowska"));
    assert_eq!(site.house_no.as_deref(), Some("01"));
    assert_eq!(site.postal_code.as_deref(), Some("00-001"));
    assert!((site.latitude.unwrap() - 52.2297).abs() < 1e-9);
    assert!((site.longitude.unwrap() - 21.0122).abs() < 1e-9);

    let raw = site.raw.as_object().expect("raw object");
    assert_eq!(raw.len(), HEADERS.len(), "raw keeps every source column");
    assert_eq!(raw["voivodeship_code_value"], json!("14"));
    assert_eq!(raw["county_code_value"], json!("1465"));
    assert_eq!(raw["municipality_code_value"], json!("146501"));
    assert_eq!(raw["city_code_value"], json!("0918123"));
    assert_eq!(raw["street_code_value"], json!("12345"));

    let missing = &sites[1];
    assert_eq!(missing.external_id, "456");
    assert_eq!(missing.latitude, None);
    assert_eq!(missing.longitude, None);
    assert_eq!(missing.raw["city_code_value"], json!(null));

    let leading = &sites[2];
    assert_eq!(leading.external_id, "000007");
    assert_eq!(leading.operator_id.as_deref(), Some("0"));
    assert_eq!(leading.name, None);
    assert_eq!(leading.voivodeship.as_deref(), Some("MAŁOPOLSKIE"));
    let raw = leading.raw.as_object().expect("raw object");
    assert_eq!(raw["county_code_value"], json!("0201"));
    assert_eq!(raw["municipality_code_value"], json!("020101"));
    assert_eq!(raw["city_code_value"], json!("0001234"));
    assert_eq!(raw["street_code_value"], json!("00099"));
}

fn site(
    external_id: &str,
    name: &str,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> BroadbandSite {
    BroadbandSite {
        external_id: external_id.to_string(),
        operator_id: Some("00042".to_string()),
        operator_name: Some("Orange Polska S.A.".to_string()),
        name: Some(name.to_string()),
        node_type: Some("WĘZEŁ".to_string()),
        voivodeship: Some("MAZOWIECKIE".to_string()),
        county: Some("Warszawa".to_string()),
        municipality: Some("Warszawa".to_string()),
        city: Some("Warszawa".to_string()),
        street: Some("ul. Marszałkowska".to_string()),
        house_no: Some("1".to_string()),
        postal_code: Some("00-001".to_string()),
        latitude,
        longitude,
        raw: json!({"id": external_id, "voivodeship_code_value": "14"}),
    }
}

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn upsert_is_idempotent_and_sets_archival_provenance(pool: PgPool) {
    let first = upsert(
        &pool,
        &[site(
            "000123",
            "Węzeł Warszawa Centrum",
            Some(52.2297),
            Some(21.0122),
        )],
        at(1),
    )
    .await
    .unwrap();
    assert_eq!(first.seen, 1);
    assert_eq!(first.changed, 1);

    let mut updated = site(
        "000123",
        "Węzeł Warszawa Centrum po zmianie",
        Some(50.0647),
        Some(19.945),
    );
    updated.operator_name = Some("Nowy operator".to_string());
    updated.raw = json!({
        "id": "000123",
        "voivodeship_code_value": "12",
        "county_code_value": "1201",
        "city_code_value": "0950681",
    });
    let second = upsert(&pool, &[updated], at(2)).await.unwrap();
    assert_eq!(second.seen, 1);
    assert_eq!(second.changed, 1);

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadband_sites WHERE source = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1, "external_id is the conflict key");

    let (
        name,
        operator_name,
        snapshot,
        license,
        attribution,
        confidence,
        latitude,
        longitude,
        raw,
        fetched_at,
    ): (
        Option<String>,
        Option<String>,
        NaiveDate,
        Option<String>,
        Option<String>,
        String,
        Option<f64>,
        Option<f64>,
        Value,
        DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT name, operator_name, snapshot_date, license, attribution,
                confidence, latitude, longitude, raw, fetched_at
         FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '000123'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(name.as_deref(), Some("Węzeł Warszawa Centrum po zmianie"));
    assert_eq!(operator_name.as_deref(), Some("Nowy operator"));
    assert_eq!(
        snapshot,
        NaiveDate::from_ymd_opt(2020, 12, 31).unwrap(),
        "the archival snapshot date is fixed at 2020-12-31"
    );
    assert_eq!(license.as_deref(), Some("CC0 1.0"));
    assert_eq!(
        attribution.as_deref(),
        Some("Urząd Komunikacji Elektronicznej")
    );
    assert_eq!(confidence, "MEDIUM");
    assert!((latitude.unwrap() - 50.0647).abs() < 1e-9);
    assert!((longitude.unwrap() - 19.945).abs() < 1e-9);
    assert_eq!(raw["voivodeship_code_value"], json!("12"));
    assert_eq!(raw["county_code_value"], json!("1201"));
    assert_eq!(raw["city_code_value"], json!("0950681"));
    assert_eq!(fetched_at, at(2));

    let (geo_lon, geo_lat): (f64, f64) = sqlx::query_as(
        "SELECT ST_X(location::geometry), ST_Y(location::geometry)
         FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '000123'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((geo_lon - 19.945).abs() < 1e-9);
    assert!((geo_lat - 50.0647).abs() < 1e-9);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_requires_half_the_existing_rows_and_is_source_scoped(pool: PgPool) {
    // Deliberately older than the threshold run_start at(3): an unscoped
    // DELETE would remove this row, so the surviving count proves the prune
    // predicate is scoped.
    sqlx::query(
        "INSERT INTO broadband_sites
             (source, external_id, snapshot_date, confidence, fetched_at)
         VALUES ('OTHER_SOURCE', 'other', DATE '2020-12-31', 'LOW', $1)",
    )
    .bind(at(1))
    .execute(&pool)
    .await
    .unwrap();

    upsert(
        &pool,
        &[
            site("1", "one", None, None),
            site("2", "two", None, None),
            site("3", "three", None, None),
            site("4", "four", None, None),
        ],
        at(1),
    )
    .await
    .unwrap();

    // One new row is 25% of the four existing rows: below the guard.
    let below = upsert(&pool, &[site("1", "one", None, None)], at(2))
        .await
        .unwrap();
    assert_eq!(below.changed, 1);
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ids, ["1", "2", "3", "4"], "a small snapshot must not prune");

    // Two new rows are exactly 50% of the four existing rows: prune runs.
    let at_threshold = upsert(
        &pool,
        &[site("1", "one", None, None), site("2", "two", None, None)],
        at(3),
    )
    .await
    .unwrap();
    assert_eq!(at_threshold.changed, 2);
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ids, ["1", "2"], "the 50% guard prunes rows from older runs");

    let other: i64 =
        sqlx::query_scalar("SELECT count(*) FROM broadband_sites WHERE source = 'OTHER_SOURCE'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other, 1, "pruning must stay scoped to the source");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn missing_coordinates_store_null_location(pool: PgPool) {
    upsert(
        &pool,
        &[
            site("with", "with coordinates", Some(52.2297), Some(21.0122)),
            site("without", "without coordinates", None, None),
            site("partial", "one coordinate only", Some(52.2297), None),
        ],
        at(1),
    )
    .await
    .unwrap();

    let published_before: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT fetched_at FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(published_before.len(), 3);

    let rows: Vec<(String, bool, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT external_id, location IS NOT NULL, latitude, longitude
         FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, "partial");
    assert!(!rows[0].1, "one coordinate is not enough for a location");
    assert!(rows[0].2.is_some());
    assert!(rows[0].3.is_none());
    assert_eq!(rows[1].0, "with");
    assert!(rows[1].1);
    assert_eq!(rows[2].0, "without");
    assert!(!rows[2].1);
    assert!(rows[2].2.is_none());
    assert!(rows[2].3.is_none());
}
