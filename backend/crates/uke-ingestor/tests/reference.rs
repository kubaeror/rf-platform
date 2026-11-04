//! Curated PKP reference-channel tests.
//!
//! The seed file lives in `backend/data/reference/pkp_channels.csv`; these
//! tests parse it and verify the database upsert is idempotent.

use std::path::Path;

use sqlx::PgPool;
use uke_ingestor::db::DbWriter;
use uke_ingestor::sources::pkp;

fn reference_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/reference/pkp_channels.csv")
}

#[test]
fn parses_pkp_reference_channels() {
    let rows = pkp::parse_reference_csv(&reference_path()).expect("parse reference CSV");

    assert_eq!(rows.len(), 2);

    let primary = &rows[0];
    assert_eq!(primary.channel_group, "PKP");
    assert_eq!(primary.channel_name, "R8");
    assert_eq!(primary.freq_hz, 150_500_000);
    assert_eq!(primary.bandwidth_hz, Some(12_500));
    assert_eq!(primary.mode.as_deref(), Some("FM"));
    assert_eq!(
        primary.description.as_deref(),
        Some("PKP R8 primary channel")
    );
    assert_eq!(primary.line_ids, vec!["1".to_string(), "2".to_string()]);
    assert_eq!(primary.source.as_deref(), Some("PLK"));
    assert_eq!(primary.source_url, None);
    assert_eq!(primary.license.as_deref(), Some("CC BY 4.0"));
    assert_eq!(primary.confidence, "MEDIUM");
    assert_eq!(
        primary.geometry, None,
        "the seed CSV has no geometry column"
    );
    assert_eq!(primary.valid_from, None);
    assert_eq!(primary.valid_to, None);

    let variant = &rows[1];
    assert_eq!(variant.channel_group, "PKP");
    assert_eq!(variant.channel_name, "R8");
    assert_eq!(variant.freq_hz, 150_125_000);
    assert_eq!(variant.bandwidth_hz, Some(12_500));
    assert_eq!(
        variant.description.as_deref(),
        Some("PKP R8 low-confidence variant")
    );
    assert_eq!(variant.line_ids, vec!["1".to_string(), "2".to_string()]);
    assert_eq!(variant.confidence, "LOW");
}

#[test]
fn parses_quoted_line_ids_and_blank_optionals() {
    let csv = concat!(
        "channel_group,channel_name,freq_hz,bandwidth_hz,mode,description,line_ids,",
        "source,source_url,license,confidence\n",
        "PKP,R8,150500000,,FM,,\"1, 2\",,,,HIGH\n",
    );

    let rows = pkp::parse_reference_csv_bytes(csv.as_bytes()).expect("parse reference bytes");

    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.freq_hz, 150_500_000);
    assert_eq!(row.bandwidth_hz, None);
    assert_eq!(row.description, None);
    assert_eq!(row.line_ids, vec!["1".to_string(), "2".to_string()]);
    assert_eq!(row.source, None);
    assert_eq!(row.source_url, None);
    assert_eq!(row.license, None);
    assert_eq!(row.confidence, "HIGH");
}

#[test]
fn parses_optional_geometry() {
    let wkt = "MULTILINESTRING((21 52,21.1 52.1),(21.2 52.2,21.3 52.3))";
    let csv = format!(
        "channel_group,channel_name,freq_hz,geometry,confidence\n\
         PKP,R8,150500000,\"{wkt}\",HIGH\n\
         PKP,R8,150125000,,LOW\n\
         PKP,R8,150000000,-,LOW\n"
    );

    let rows = pkp::parse_reference_csv_bytes(csv.as_bytes()).expect("parse reference bytes");

    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].geometry.as_deref(), Some(wkt));
    assert_eq!(rows[1].geometry, None, "blank geometry is optional");
    assert_eq!(rows[2].geometry, None, "dash marks a missing geometry");
}

#[test]
fn rejects_unknown_confidence() {
    let csv = concat!(
        "channel_group,channel_name,freq_hz,confidence\n",
        "PKP,R8,150500000,CERTAIN\n",
    );

    let error =
        pkp::parse_reference_csv_bytes(csv.as_bytes()).expect_err("invalid confidence is rejected");

    assert!(
        matches!(error, uke_ingestor::IngestError::Parse(ref message) if message.contains("confidence")),
        "unexpected error: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn seed_reference_channels_is_idempotent(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let path = reference_path();

    let first = pkp::seed_reference(&writer, &path)
        .await
        .expect("seed reference channels");
    assert_eq!(first.rows_read, 2);
    assert_eq!(first.inserted, 2);

    let second = pkp::seed_reference(&writer, &path)
        .await
        .expect("seed reference channels again");
    assert_eq!(second.inserted, 0);
    assert_eq!(second.updated, 2);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM reference_channels")
        .fetch_one(&pool)
        .await
        .expect("reference channels are readable");
    assert_eq!(count, 2);

    let rows: Vec<(i64, String, Vec<String>)> = sqlx::query_as(
        "SELECT freq_hz, confidence, line_ids FROM reference_channels ORDER BY freq_hz",
    )
    .fetch_all(&pool)
    .await
    .expect("reference channel rows are readable");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, 150_125_000);
    assert_eq!(rows[0].1, "LOW");
    assert_eq!(rows[0].2, vec!["1".to_string(), "2".to_string()]);
    assert_eq!(rows[1].0, 150_500_000);
    assert_eq!(rows[1].1, "MEDIUM");
    assert_eq!(rows[1].2, vec!["1".to_string(), "2".to_string()]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn seed_reference_channels_updates_geometry(pool: PgPool) {
    let directory = tempfile::tempdir().expect("create temporary directory");
    let path = directory.path().join("pkp_channels_geometry.csv");
    let first_wkt = "MULTILINESTRING((21 52,21.1 52.1),(21.2 52.2,21.3 52.3))";
    let second_wkt = "MULTILINESTRING((22 53,22.1 53.1))";

    // The CSV geometry column must hold MULTILINESTRING WKT: the writer uses
    // `ST_GeomFromText` without `ST_Multi`, so it makes no explicit promotion.
    // (PostGIS still coerces a single LINESTRING through the column typmod
    // today, but the CSV contract stays MULTILINESTRING.)
    let write_csv = |primary_wkt: &str, variant_wkt: &str| {
        std::fs::write(
            &path,
            format!(
                "channel_group,channel_name,freq_hz,geometry,confidence\n\
                 PKP,R8,150500000,\"{primary_wkt}\",HIGH\n\
                 PKP,R8,150125000,\"{variant_wkt}\",LOW\n"
            ),
        )
        .expect("write temporary reference CSV");
    };

    let writer = DbWriter::new(pool.clone());

    write_csv(first_wkt, "");
    let first = pkp::seed_reference(&writer, &path)
        .await
        .expect("seed reference channels with geometry");
    assert_eq!(first.inserted, 2);

    let (text, kind, srid): (Option<String>, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT ST_AsText(geometry), ST_GeometryType(geometry), ST_SRID(geometry) \
         FROM reference_channels WHERE freq_hz = 150500000",
    )
    .fetch_one(&pool)
    .await
    .expect("reference channel geometry is readable");
    assert_eq!(text.as_deref(), Some(first_wkt));
    assert_eq!(
        kind.as_deref(),
        Some("ST_MultiLineString"),
        "the stored geometry must be a MULTILINESTRING"
    );
    assert_eq!(srid, Some(4326), "the stored geometry keeps SRID 4326");

    let variant_geometry: Option<String> = sqlx::query_scalar(
        "SELECT ST_AsText(geometry) FROM reference_channels WHERE freq_hz = 150125000",
    )
    .fetch_one(&pool)
    .await
    .expect("variant geometry is readable");
    assert_eq!(
        variant_geometry, None,
        "a variant row with no geometry stores NULL"
    );

    write_csv(second_wkt, "");
    let second = pkp::seed_reference(&writer, &path)
        .await
        .expect("re-seed reference channels with changed geometry");
    assert_eq!(second.inserted, 0);
    assert_eq!(second.updated, 2);

    let text: Option<String> = sqlx::query_scalar(
        "SELECT ST_AsText(geometry) FROM reference_channels WHERE freq_hz = 150500000",
    )
    .fetch_one(&pool)
    .await
    .expect("reference channel geometry is readable");
    assert_eq!(
        text.as_deref(),
        Some(second_wkt),
        "conflict update replaces geometry"
    );

    let variant_still_null: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM reference_channels \
         WHERE freq_hz = 150125000 AND geometry IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("variant geometry is readable");
    assert_eq!(variant_still_null, 1, "the variant stays NULL");

    // A conflict update also clears an existing geometry when the new CSV row
    // leaves it blank.
    write_csv("", "");
    let third = pkp::seed_reference(&writer, &path)
        .await
        .expect("re-seed reference channels without geometry");
    assert_eq!(third.inserted, 0);
    assert_eq!(third.updated, 2);

    let remaining_geometry: i64 =
        sqlx::query_scalar("SELECT count(*) FROM reference_channels WHERE geometry IS NOT NULL")
            .fetch_one(&pool)
            .await
            .expect("reference channels are readable");
    assert_eq!(
        remaining_geometry, 0,
        "a conflict update must replace a non-NULL geometry with NULL"
    );
}
