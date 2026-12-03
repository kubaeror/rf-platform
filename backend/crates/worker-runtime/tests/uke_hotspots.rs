use chrono::Utc;
use serde_json::{Value, json};
use worker_runtime::sources::uke_hotspots::{Hotspot, parse_xlsx, upsert};

const HEADERS: [&str; 18] = [
    "id",
    "name",
    "province_name",
    "province_code",
    "district_name",
    "district_code",
    "commune_name",
    "commune_code",
    "commune_type",
    "city_name",
    "city_code",
    "street",
    "street_no",
    "latitude",
    "longitude",
    "range",
    "regulation_url",
    "is_deleted",
];

/// Builds a one-sheet JST workbook with the exact 18 source headers.
///
/// Columns holding text in the real UKE export (including coordinates) are
/// written as strings; numeric columns stay numeric.
fn workbook(rows: &[Vec<Value>]) -> Vec<u8> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    for (column, header) in HEADERS.iter().enumerate() {
        sheet.write_string(0, column as u16, *header).unwrap();
    }
    for (offset, values) in rows.iter().enumerate() {
        let row = (offset + 1) as u32;
        assert_eq!(values.len(), HEADERS.len());
        for (column, value) in values.iter().enumerate() {
            let column = column as u16;
            match value {
                Value::Null => {}
                Value::Bool(value) => {
                    sheet.write_boolean(row, column, *value).unwrap();
                }
                Value::Number(value) => {
                    sheet
                        .write_number(row, column, value.as_f64().unwrap())
                        .unwrap();
                }
                Value::String(value) => {
                    sheet.write_string(row, column, value).unwrap();
                }
                other => panic!("unsupported fixture value {other}"),
            }
        }
    }
    workbook.save_to_buffer().unwrap()
}

/// The real 2026 JST row 12514: `latitude` is the PUWG-92 easting and
/// `longitude` the northing.
fn valid_row() -> Vec<Value> {
    vec![
        json!(12514),
        json!("Teren przy Basenie \"KAPRY\""),
        json!("MAZOWIECKIE"),
        json!(14),
        json!("pruszkowski"),
        json!(21),
        json!("Pruszków"),
        json!(2),
        json!(1),
        json!("Pruszków"),
        json!(921510),
        json!("Pruszków"),
        Value::Null,
        json!("624603.0000000000"),
        json!("478898.0000000000"),
        json!(0),
        Value::Null,
        json!("false"),
    ]
}

#[test]
fn parses_jst_rows_and_rejects_corrupt_or_deleted_entries() {
    let mut corrupt = valid_row();
    corrupt[0] = json!(18013);
    corrupt[1] = Value::Null;
    corrupt[13] = json!("-1653707.403145203");
    corrupt[14] = json!(-5300000);

    let mut deleted = valid_row();
    deleted[0] = json!(12517);
    deleted[7] = json!(61);
    deleted[17] = json!("true");

    let bytes = workbook(&[valid_row(), corrupt, deleted]);
    let report = parse_xlsx(&bytes).unwrap();

    assert_eq!(report.entries.len(), 1, "only the valid row survives");
    assert_eq!(report.skipped, 2);
    let hotspot = &report.entries[0];
    assert_eq!(hotspot.external_id, "12514");
    assert_eq!(
        hotspot.name.as_deref(),
        Some("Teren przy Basenie \"KAPRY\"")
    );

    // PUWG-92 (easting, northing) -> WGS84 (lat, lon). Reading the source
    // columns as WGS84 would not yield a Polish point.
    assert!(
        (hotspot.latitude - 52.16).abs() < 0.01,
        "latitude {}",
        hotspot.latitude
    );
    assert!(
        (hotspot.longitude - 20.82).abs() < 0.01,
        "longitude {}",
        hotspot.longitude
    );

    let tags = hotspot.tags.as_object().expect("tags object");
    let mut keys: Vec<&str> = tags.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut expected = vec![
        "province_name",
        "province_code",
        "district_name",
        "district_code",
        "commune_name",
        "commune_code",
        "commune_type",
        "city_name",
        "city_code",
        "street",
        "street_no",
        "range",
        "regulation_url",
    ];
    expected.sort_unstable();
    assert_eq!(keys, expected);
    assert_eq!(tags["province_name"], json!("MAZOWIECKIE"));
    assert_eq!(tags["province_code"], json!(14));
    assert_eq!(tags["range"], json!(0));
    assert_eq!(tags["regulation_url"], Value::Null);
}

#[test]
fn normalizes_nbsp_dot_urls_and_whitespace() {
    let mut row = valid_row();
    row[2] = json!(" \u{a0}MAZOWIECKIE\u{a0} ");
    row[11] = json!("ul. Testowa\u{a0}");
    row[12] = json!(" 12 ");
    row[16] = json!(".");

    let report = parse_xlsx(&workbook(&[row])).unwrap();
    assert_eq!(report.entries.len(), 1);
    let tags = report.entries[0].tags.as_object().unwrap();
    assert_eq!(tags["province_name"], json!("MAZOWIECKIE"));
    assert_eq!(tags["street"], json!("ul. Testowa"));
    assert_eq!(tags["street_no"], json!("12"));
    assert_eq!(tags["regulation_url"], Value::Null);
}

fn hotspot(external_id: &str, name: &str) -> Hotspot {
    Hotspot {
        external_id: external_id.to_string(),
        name: Some(name.to_string()),
        tags: json!({
            "province_name": "MAZOWIECKIE",
            "province_code": 14,
            "district_name": "pruszkowski",
            "district_code": 21,
            "commune_name": "Pruszków",
            "commune_code": 2,
            "commune_type": 1,
            "city_name": "Pruszków",
            "city_code": 921510,
            "street": "Pruszków",
            "street_no": null,
            "range": 0,
            "regulation_url": null
        }),
        latitude: 52.162_096_9,
        longitude: 20.822_242_4,
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_is_idempotent_and_updates_name_and_tags(pool: sqlx::PgPool) {
    let run_start = Utc::now();
    let first = upsert(&pool, &[hotspot("12514", "Old name")], run_start)
        .await
        .unwrap();
    assert_eq!(first.seen, 1);
    assert_eq!(first.changed, 1);

    let upserted = upsert(&pool, &[hotspot("12514", "New name")], Utc::now())
        .await
        .unwrap();
    assert_eq!(upserted.changed, 1);

    let (count, name, tags, lat, lon): (i64, Option<String>, Value, f64, f64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'),
                name,
                tags,
                ST_Y(location::geometry),
                ST_X(location::geometry)
         FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' AND external_id = '12514'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(name.as_deref(), Some("New name"));
    assert_eq!(tags["province_name"], json!("MAZOWIECKIE"));
    assert!((lat - 52.162_096_9).abs() < 1e-6);
    assert!((lon - 20.822_242_4).abs() < 1e-6);

    let (category, license, attribution, confidence): (String, String, String, String) =
        sqlx::query_as(
            "SELECT category, license, attribution, confidence
             FROM external_sites
             WHERE source = 'UKE_HOTSPOTS' AND external_id = '12514'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(category, "HOTSPOT");
    assert_eq!(license, "CC0 1.0");
    assert_eq!(attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(confidence, "HIGH");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_removes_entries_missing_from_a_full_snapshot_and_keeps_other_sources(
    pool: sqlx::PgPool,
) {
    upsert(
        &pool,
        &[hotspot("1", "One"), hotspot("2", "Two")],
        Utc::now(),
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO external_sites (source, external_id, category, name)
         VALUES ('OTHER', '1', 'HOTSPOT', 'Other source')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let run_start = Utc::now();
    upsert(&pool, &[hotspot("1", "One")], run_start)
        .await
        .unwrap();

    let (uke, other): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'),
                (SELECT count(*) FROM external_sites WHERE source = 'OTHER')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uke, 1);
    assert_eq!(other, 1, "prune must not touch other sources");
    let remaining: String =
        sqlx::query_scalar("SELECT external_id FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, "1");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn small_snapshot_below_half_does_not_prune(pool: sqlx::PgPool) {
    upsert(
        &pool,
        &[
            hotspot("1", "One"),
            hotspot("2", "Two"),
            hotspot("3", "Three"),
            hotspot("4", "Four"),
        ],
        Utc::now(),
    )
    .await
    .unwrap();

    let run_start = Utc::now();
    upsert(&pool, &[hotspot("1", "One")], run_start)
        .await
        .unwrap();

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 4, "a sub-half snapshot must not prune");

    let full = upsert(
        &pool,
        &[hotspot("1", "One"), hotspot("2", "Two")],
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(full.seen, 2);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 2, "a half-or-larger snapshot prunes");
}
