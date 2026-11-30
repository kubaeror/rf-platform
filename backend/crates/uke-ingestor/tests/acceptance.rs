//! End-to-end acceptance coverage for the fixture pipeline.
//!
//! The test is ignored because it needs a local PostGIS server (`DATABASE_URL`)
//! and runs the real migrations through `sqlx::test`. It ingests the committed
//! fixture manifest, seeds the bundled reference CSV, and asserts the database
//! contract: counts, idempotency, expiration/reactivation, RODO minimisation,
//! packed coordinates, GSM-R sites, PKP joins, and reference confidence.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use bytes::Bytes;
use chrono::{NaiveDate, Utc};
use core_models::enums::SiteCategory;
use rust_xlsxwriter::Workbook;
use sqlx::PgPool;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::config::Config;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::db::DbWriter;
use uke_ingestor::drafts::{ParseContext, ParsedData};
use uke_ingestor::pipeline::{
    IngestContext, RunOptions, SourceReport, load_fixture_snapshots, run_parsed, run_snapshots,
};
use uke_ingestor::sources::{Source, gsm, pkp};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn reference_csv() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/reference/pkp_channels.csv")
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn context(pool: &PgPool) -> IngestContext {
    let config = Config::from_lookup(|_| None).expect("config defaults");
    IngestContext::new(
        config,
        RunOptions {
            fixture_dir: Some(fixtures_dir()),
            dry_run: false,
            force: true,
            limit: None,
            ..RunOptions::default()
        },
        Some(DbWriter::new(pool.clone())),
        None,
    )
    .expect("acceptance context")
}

fn rrl_snapshot(snapshot_date: NaiveDate, filename: &str) -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date,
        resource_url: format!("fixture://{filename}"),
        filename: filename.to_string(),
        format: "zip".to_string(),
        title: "Wykaz pozwolen radiowych".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

/// Headers observed in the GSM dataset (`1075`) workbooks.
const GSM_HEADERS: [&str; 11] = [
    "Nazwa operatora",
    "Nr decyzji",
    "Rodzaj decyzji",
    "Data wydania",
    "Data ważności",
    "Dł geogr stacji",
    "Szer geogr stacji",
    "Miejscowość",
    "Lokalizacja",
    "IdStacji",
    "TERYT",
];

fn gsm_snapshot() -> Snapshot {
    Snapshot {
        source: Source::Gsm,
        dataset_id: "1075".to_string(),
        snapshot_date: date(2026, 9, 30),
        resource_url: "fixture://gsm-phase0.zip".to_string(),
        filename: "gsm-phase0.zip".to_string(),
        format: "zip".to_string(),
        title: "Stacje sieci komórkowych".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn gsm_workbook(rows: &[[&str; 11]]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();

    for (column, header) in GSM_HEADERS.iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write GSM header");
    }
    for (row_index, row) in rows.iter().enumerate() {
        for (column, value) in row.iter().enumerate() {
            sheet
                .write_string((row_index + 1) as u32, column as u16, *value)
                .expect("write GSM row");
        }
    }

    workbook.save_to_buffer().expect("serialize GSM workbook")
}

fn gsm_archive(rows: &[[&str; 11]]) -> Bytes {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer
            .start_file("5G700.xlsx", options)
            .expect("start GSM ZIP entry");
        writer
            .write_all(&gsm_workbook(rows))
            .expect("write GSM ZIP entry");
        writer.finish().expect("finish GSM ZIP");
    }
    Bytes::from(cursor.into_inner())
}

fn assert_reports_succeeded(reports: &[SourceReport]) {
    for report in reports {
        assert!(
            report.error.is_none(),
            "{} failed: {:?}",
            report.source.as_str(),
            report.error
        );
    }
}

async fn counts(pool: &PgPool) -> (i64, i64, i64, i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM stations), \
                (SELECT count(*) FROM station_channels), \
                (SELECT count(*) FROM station_sources), \
                (SELECT count(*) FROM station_history), \
                (SELECT count(*) FROM network_sites), \
                (SELECT count(*) FROM pkp_lines), \
                (SELECT count(*) FROM pkp_gsm_r_segments), \
                (SELECT count(*) FROM reference_channels)",
    )
    .fetch_one(pool)
    .await
    .expect("table counts are readable")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fixture_pipeline_satisfies_the_acceptance_contract(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let ctx = context(&pool);

    // 1. Ingest every manifest snapshot through the shared pipeline.
    let snapshots = load_fixture_snapshots(&fixtures_dir()).expect("load fixture manifest");
    let reports = run_snapshots(&ctx, snapshots.clone())
        .await
        .expect("run fixture snapshots");
    assert_eq!(reports.len(), Source::all().len(), "one report per source");
    assert_reports_succeeded(&reports);

    // 2. Seed the bundled curated PKP reference channels.
    pkp::seed_reference(&writer, &reference_csv())
        .await
        .expect("seed bundled reference channels");

    // 3. Core tables are populated and every run succeeded.
    let (stations, channels, sources, _, _, _, _, _) = counts(&pool).await;
    assert!(stations > 0, "expected stations, got {stations}");
    assert!(channels > 0, "expected station channels, got {channels}");
    assert!(sources > 0, "expected station sources, got {sources}");

    let failed_runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status <> 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .expect("ingest runs are readable");
    assert_eq!(failed_runs, 0, "every ingest run must succeed");

    let (phase, processed, total, rows_read): (String, i64, Option<i64>, i64) = sqlx::query_as(
        "SELECT phase, rows_processed, rows_total, rows_read FROM ingest_runs \
         WHERE status = 'SUCCEEDED' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("latest successful run is readable");
    assert_eq!(phase, "DONE");
    assert_eq!(processed, total.expect("finished run has a total"));
    assert!(processed <= rows_read);

    // 4. A forced rerun is idempotent: no new rows and no duplicate history.
    let before = counts(&pool).await;
    let rerun = run_snapshots(&ctx, snapshots)
        .await
        .expect("rerun fixture snapshots");
    assert_reports_succeeded(&rerun);
    let after = counts(&pool).await;
    assert_eq!(
        before, after,
        "a forced rerun must not add stations, channels, sources, history, \
         network sites, PKP rows, or reference channels"
    );

    // 5. The AB/BA radiolink rows collapse to one station with two sources and
    // two channels.
    let link: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT s.id), count(DISTINCT ss.id), count(DISTINCT sc.id) \
         FROM stations s \
         LEFT JOIN station_sources ss ON ss.station_id = s.id \
         LEFT JOIN station_channels sc ON sc.station_id = s.id \
         WHERE s.source_type = 'RADIOLINK' AND s.permit_number = $1",
    )
    .bind("4071.2019.5")
    .fetch_one(&pool)
    .await
    .expect("radiolink station is readable");
    assert_eq!(
        link,
        (1, 2, 2),
        "AB/BA permit must be one station with two sources and two channels"
    );

    // 6. Amateur rows keep no personal fields, and city-only rows stay unknown.
    let personal_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM station_sources \
         WHERE source_type = 'AMATEUR' AND ( \
             raw::text ILIKE '%applicant%' \
             OR raw::text ILIKE '%enduser%' \
             OR raw::text ILIKE '%end_user%' \
             OR raw::text ILIKE '%street%' \
             OR raw::text ILIKE '%house%' \
             OR raw::text ILIKE '%station_number%' \
             OR raw::text LIKE '%Janina%' \
             OR raw::text LIKE '%Kowalska%' \
             OR raw::text LIKE '%Prywatna%' \
             OR raw::text LIKE '%Zbigniew%' \
             OR raw::text LIKE '%Nowacki%' \
             OR raw::text LIKE '%Tajna%' \
             OR raw::text LIKE '%SN-4242%' \
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("amateur sources are readable");
    assert_eq!(personal_rows, 0, "amateur raw data must be minimised");

    let city_only: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stations \
         WHERE source_type = 'AMATEUR' AND location IS NULL \
           AND location_precision = 'UNKNOWN' AND location_name IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("amateur stations are readable");
    assert!(
        city_only > 0,
        "expected a city-only amateur row with unknown precision"
    );

    // 7. Packed DMS coordinates are preserved for PWP and airport rows.
    for source_type in ["PWP", "AIRPORT"] {
        let packed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM stations \
             WHERE source_type = $1 AND location_precision = 'PACKED_DMS'",
        )
        .bind(source_type)
        .fetch_one(&pool)
        .await
        .expect("packed DMS stations are readable");
        assert!(
            packed > 0,
            "{source_type} fixture must produce PACKED_DMS stations"
        );
    }

    // 8. The GSM snapshot includes the PKP GSM-R network.
    let gsm_r: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_sites WHERE network_type = 'GSM-R'")
            .fetch_one(&pool)
            .await
            .expect("network sites are readable");
    assert!(gsm_r > 0, "expected a GSM-R network site");

    // 9. PKP lines and GSM-R segments exist and the foreign key joins.
    let (lines, segments, joined): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM pkp_lines), \
                (SELECT count(*) FROM pkp_gsm_r_segments), \
                (SELECT count(*) FROM pkp_lines l \
                 JOIN pkp_gsm_r_segments s USING (line_number))",
    )
    .fetch_one(&pool)
    .await
    .expect("PKP tables are readable");
    assert!(lines > 0, "expected PKP lines");
    assert!(segments > 0, "expected PKP GSM-R segments");
    assert!(joined > 0, "PKP GSM-R segments must join their line");

    let orphan_segments: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pkp_gsm_r_segments s \
         LEFT JOIN pkp_lines l USING (line_number) WHERE l.id IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("PKP orphan check is readable");
    assert_eq!(orphan_segments, 0, "PKP GSM-R segments must not be orphans");

    // 10. The reference seed has both curated R8 channels.
    let (r8, medium, low): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM reference_channels \
                 WHERE channel_group = 'PKP' AND channel_name = 'R8'), \
                (SELECT count(*) FROM reference_channels \
                 WHERE channel_group = 'PKP' AND channel_name = 'R8' \
                   AND confidence = 'MEDIUM'), \
                (SELECT count(*) FROM reference_channels \
                 WHERE channel_group = 'PKP' AND channel_name = 'R8' \
                   AND confidence = 'LOW')",
    )
    .fetch_one(&pool)
    .await
    .expect("reference channels are readable");
    assert_eq!(r8, 2, "expected exactly two R8 reference rows");
    assert_eq!(medium, 1, "expected one MEDIUM R8 row");
    assert_eq!(low, 1, "expected one LOW R8 row");

    // 11. Expiration and reappearance: the removed snapshot is the latest and
    // non-empty, so only the station missing from it expires.
    let removed = rrl_snapshot(date(2026, 10, 1), "rrl_removed.zip");
    let reports = run_snapshots(&ctx, vec![removed])
        .await
        .expect("run removed RRL snapshot");
    assert_reports_succeeded(&reports);
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].rows_read > 0,
        "the removed snapshot must be non-empty"
    );
    assert_eq!(reports[0].expired, 1, "the missing RRL station must expire");

    let removed_status: String = sqlx::query_scalar(
        "SELECT status::text FROM stations WHERE source_type = 'RRL' AND station_name = $1",
    )
    .bind("ML")
    .fetch_one(&pool)
    .await
    .expect("removed RRL station is readable");
    let retained_status: String = sqlx::query_scalar(
        "SELECT status::text FROM stations WHERE source_type = 'RRL' AND station_name = $1",
    )
    .bind("Starachowice 1")
    .fetch_one(&pool)
    .await
    .expect("retained RRL station is readable");
    assert_eq!(removed_status, "EXPIRED");
    assert_eq!(retained_status, "ACTIVE");

    let expired_history: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE s.source_type = 'RRL' AND s.station_name = $1 \
           AND h.action = 'EXPIRED' AND h.snapshot_date = $2",
    )
    .bind("ML")
    .bind(date(2026, 10, 1))
    .fetch_one(&pool)
    .await
    .expect("expiration history is readable");
    assert!(
        expired_history > 0,
        "the removed station must record an EXPIRED history row"
    );

    let reappeared = rrl_snapshot(date(2026, 10, 2), "rrl.zip");
    let reports = run_snapshots(&ctx, vec![reappeared])
        .await
        .expect("run reappeared RRL snapshot");
    assert_reports_succeeded(&reports);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].expired, 0);

    let reactivated_status: String = sqlx::query_scalar(
        "SELECT status::text FROM stations WHERE source_type = 'RRL' AND station_name = $1",
    )
    .bind("ML")
    .fetch_one(&pool)
    .await
    .expect("reactivated RRL station is readable");
    assert_eq!(reactivated_status, "ACTIVE");

    let reactivated_history: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE s.source_type = 'RRL' AND s.station_name = $1 AND h.action = 'REACTIVATED'",
    )
    .bind("ML")
    .fetch_one(&pool)
    .await
    .expect("station history is readable");
    assert!(
        reactivated_history > 0,
        "reappearance must record a REACTIVATED history row"
    );

    // 12. Nothing failed along the way.
    let failed_runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status <> 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .expect("ingest runs are readable");
    assert_eq!(failed_runs, 0, "every ingest run must end SUCCEEDED");
}

/// A GSM-like snapshot proves the Phase 0 contract through the real pipeline:
/// a site without coordinates is persisted with a NULL location, a non-default
/// `site_category` survives the database round trip, and duplicate source rows
/// are reported as `rows_deduplicated` on the completed run.
#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gsm_missing_coordinates_and_quality_counters_survive_the_database(pool: PgPool) {
    const MISSING: [&str; 11] = [
        "Orange",
        "DZC.WAN.5111.1.2025.2",
        "zmP",
        "2025-01-01",
        "2035-12-31",
        "",
        "",
        "Konstancin",
        "",
        "14841",
        "1418023",
    ];
    const WITH_COORDINATES: [&str; 11] = [
        "Orange",
        "DZC.WAN.5111.9.2025.2",
        "zmP",
        "2025-01-01",
        "2035-12-31",
        "21E04'59\"",
        "52N04'44\"",
        "Warszawa",
        "",
        "14842",
        "1465011",
    ];

    let snapshot = gsm_snapshot();
    let archive = RawArchive::from_bytes(
        &snapshot,
        gsm_archive(&[MISSING, MISSING, WITH_COORDINATES]),
        u64::MAX,
    )
    .expect("build GSM archive");
    let parse_context = ParseContext::new(snapshot.clone(), Utc::now());
    let mut parsed = gsm::parse(&archive, &parse_context).expect("parse GSM archive");

    assert_eq!(parsed.rows_read, 3, "two duplicate plus one distinct row");
    assert_eq!(parsed.rows_skipped, 0);
    let ParsedData::NetworkSites(sites) = &mut parsed.data else {
        panic!("expected network sites, got {:?}", parsed.data);
    };
    assert_eq!(sites.len(), 2, "exact duplicates must collapse");

    // Force a non-default category so the assertion cannot pass through the
    // database default. BTS is checked on the coordinate-less site below.
    let other = sites
        .iter_mut()
        .find(|site| site.site_ref.as_deref() == Some("14842"))
        .expect("distinct site is present");
    other.site_category = SiteCategory::Other;

    let ctx = context(&pool);
    let counts = run_parsed(&ctx, &snapshot, parsed)
        .await
        .expect("write parsed GSM snapshot");

    assert_eq!(counts.rows_read, 3);
    assert_eq!(counts.rows_skipped, 0);
    assert_eq!(
        counts.rows_deduplicated, 1,
        "one duplicate source row must be reported as deduplicated"
    );
    assert_eq!(counts.inserted, 2);
    assert_eq!(counts.updated, 0);

    let (location_is_null, site_category, network_type, location_name): (
        bool,
        String,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT location IS NULL, site_category, network_type, location_name \
         FROM network_sites WHERE site_ref = $1",
    )
    .bind("14841")
    .fetch_one(&pool)
    .await
    .expect("coordinate-less network site is readable");
    assert!(
        location_is_null,
        "a GSM site without coordinates must persist location = NULL"
    );
    assert_eq!(
        site_category, "BTS",
        "GSM sites default to the BTS category"
    );
    assert_eq!(
        network_type, "NR",
        "the workbook still determines the network type"
    );
    assert_eq!(location_name.as_deref(), Some("Konstancin"));

    let (other_category, other_location_is_null): (String, bool) = sqlx::query_as(
        "SELECT site_category, location IS NULL FROM network_sites WHERE site_ref = $1",
    )
    .bind("14842")
    .fetch_one(&pool)
    .await
    .expect("OTHER network site is readable");
    assert_eq!(
        other_category, "OTHER",
        "site_category must survive the draft-to-database round trip"
    );
    assert!(!other_location_is_null);

    let (rows_read, rows_skipped, rows_deduplicated, rows_total, rows_processed): (
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        i64,
    ) = sqlx::query_as(
        "SELECT rows_read, rows_skipped, rows_deduplicated, rows_total, rows_processed \
         FROM ingest_runs ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("completed run is readable");
    assert_eq!(
        (
            rows_read,
            rows_skipped,
            rows_deduplicated,
            rows_total,
            rows_processed
        ),
        (3, Some(0), Some(1), Some(2), 2),
        "the completed run must persist counters and the prepared total"
    );
}
