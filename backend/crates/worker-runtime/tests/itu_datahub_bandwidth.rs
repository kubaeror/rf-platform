//! ITU DataHub offline bandwidth parser and import tests.
//!
//! Run ignored database tests with a local PostGIS database:
//! `cargo test -p worker-runtime --test itu_datahub_bandwidth -- --ignored --test-threads=1`

use serde_json::Value;
use sqlx::PgPool;
use worker_runtime::sources::itu_datahub_bandwidth::{
    DATASET_NAME, INDICATORS, SOURCE, import_itu_datahub_export, parse_itu_datahub_csv,
};

const HEADER: &str = "SeriesID,SeriesCode,Series,Unit,Database,Year,AreaName,AreaCode,DisaggregationGroup,Disaggregation1,Disaggregation2,Value,Notes,Source,LastModifiedOn";

fn csv(rows: &[&str]) -> Vec<u8> {
    format!("{HEADER}\n{}\n", rows.join("\n")).into_bytes()
}

#[test]
fn parser_keeps_both_itu_bandwidth_series_from_scope_years_and_ignores_notes() {
    let bytes = csv(&[
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,1234.5,Note with, commas and "quotes",ITU,2026-10-21"#,
        r#"451,i994,International bandwidth usage per inhabitant (bit/s),per inhabitant,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,617.25,,ITU,2026-10-21"#,
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2023,Germany,DEU,,,,500,,ITU,2026-10-21"#,
        r#"451,i994,International bandwidth usage per inhabitant (bit/s),per inhabitant,ITU World Telecommunication Indicators Database,2023,Germany,DEU,,,,250,,ITU,2026-10-21"#,
        // Ignored: another series and a pre-2000 year.
        r#"11620,i994u,International bandwidth usage per Internet user (bit/s),per Internet user,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,999,,ITU,2026-04-25"#,
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,1999,Poland,POL,,,,100,,ITU,2026-10-21"#,
        // Ignored: malformed continuation line from an unrelated unquoted note.
        r#"Telematics (MPT).; UN Population Division,2026-10-21"#,
    ]);
    let points = parse_itu_datahub_csv(&bytes).expect("parse ITU CSV");
    assert_eq!(points.len(), 4);
    assert_eq!(points[0].country_iso3, "POL");
    assert_eq!(points[0].year, 2024);
    assert_eq!(points[0].indicator, "IT.NET.BNDW");
    assert_eq!(points[0].value, 1234.5);
    assert_eq!(points[0].unit, "Mbps");
    assert_eq!(points[1].indicator, "IT.NET.BNDW.PC");
    assert_eq!(points[1].value, 617.25);
    assert_eq!(points[1].unit, "bps_per_user");
    assert_eq!(points[2].country_iso3, "DEU");
    assert!(points.iter().all(|point| point.year >= 2000));
    assert_eq!(INDICATORS, ["IT.NET.BNDW", "IT.NET.BNDW.PC"]);
}

#[test]
fn parser_rejects_bad_header_and_bad_target_rows() {
    let bad_header = b"SeriesID,Year,AreaCode,Value\n242,2024,POL,1\n";
    assert!(parse_itu_datahub_csv(bad_header).is_err());

    let bad_value = csv(&[
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,abc,,ITU,2026-10-21"#,
    ]);
    assert!(parse_itu_datahub_csv(&bad_value).is_err());

    let duplicate = csv(&[
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,10,,ITU,2026-10-21"#,
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,20,,ITU,2026-10-21"#,
    ]);
    assert!(parse_itu_datahub_csv(&duplicate).is_err());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn import_dry_run_and_gate_and_audit(pool: PgPool) {
    let bytes = csv(&[
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,1000,,ITU,2026-10-21"#,
        r#"451,i994,International bandwidth usage per inhabitant (bit/s),per inhabitant,ITU World Telecommunication Indicators Database,2024,Poland,POL,,,,500,,ITU,2026-10-21"#,
        r#"242,i4214,"International bandwidth usage, in Mbit/s ",Mbit/s,ITU World Telecommunication Indicators Database,2023,Germany,DEU,,,,400,,ITU,2026-10-21"#,
        r#"451,i994,International bandwidth usage per inhabitant (bit/s),per inhabitant,ITU World Telecommunication Indicators Database,2023,Germany,DEU,,,,200,,ITU,2026-10-21"#,
    ]);

    let preview = import_itu_datahub_export(&pool, &bytes, true)
        .await
        .expect("dry-run import");
    assert_eq!(preview.accepted, 4);
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_country_bandwidth WHERE source_key = $1")
            .bind(SOURCE)
            .fetch_one(&pool)
            .await
            .expect("count rows");
    assert_eq!(rows, 0);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = $1")
        .bind(SOURCE)
        .execute(&pool)
        .await
        .expect("disable source");
    let error = import_itu_datahub_export(&pool, &bytes, false)
        .await
        .expect_err("disabled source gate");
    assert!(
        error
            .to_string()
            .contains("source gate blocked: ITU_DATAHUB_BANDWIDTH")
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_country_bandwidth WHERE source_key = $1")
            .bind(SOURCE)
            .fetch_one(&pool)
            .await
            .expect("count rows after blocked import");
    assert_eq!(rows, 0);

    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = $1")
        .bind(SOURCE)
        .execute(&pool)
        .await
        .expect("enable source");
    let summary = import_itu_datahub_export(&pool, &bytes, false)
        .await
        .expect("real import");
    assert_eq!(summary.accepted, 4);
    let rows: Vec<(String, i16, String, f64, String, bool)> = sqlx::query_as(
        "SELECT country_code::text, year, indicator, value::float8, unit, active
         FROM network_country_bandwidth WHERE source_key = $1
         ORDER BY country_code, indicator",
    )
    .bind(SOURCE)
    .fetch_all(&pool)
    .await
    .expect("read rows");
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0],
        (
            "DE".into(),
            2023,
            "IT.NET.BNDW".into(),
            400.0,
            "Mbps".into(),
            true
        )
    );
    assert_eq!(
        rows[1],
        (
            "DE".into(),
            2023,
            "IT.NET.BNDW.PC".into(),
            200.0,
            "bps_per_user".into(),
            true
        )
    );
    assert_eq!(
        rows[2],
        (
            "PL".into(),
            2024,
            "IT.NET.BNDW".into(),
            1000.0,
            "Mbps".into(),
            true
        )
    );
    assert_eq!(
        rows[3],
        (
            "PL".into(),
            2024,
            "IT.NET.BNDW.PC".into(),
            500.0,
            "bps_per_user".into(),
            true
        )
    );

    let audit: (String, String, Value) = sqlx::query_as(
        "SELECT dataset_name, dataset_version, record_counts
         FROM network_import_runs WHERE source_key = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(SOURCE)
    .fetch_one(&pool)
    .await
    .expect("audit row");
    assert_eq!(audit.0, DATASET_NAME);
    assert_eq!(audit.1, "2023:2024");
    assert_eq!(audit.2["IT.NET.BNDW"], 2);
    assert_eq!(audit.2["IT.NET.BNDW.PC"], 2);
}
