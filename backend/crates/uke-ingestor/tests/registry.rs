//! UKE registry PDF parser tests.
//!
//! `pdftotext` is not installed on the test host, so these tests exercise the
//! pure text parser against `pdftotext -layout` fixtures and the plain-text
//! archive path. The fixtures keep the published registry rows verbatim.

use bytes::Bytes;
use chrono::{NaiveDate, TimeZone, Utc};
use core_models::enums::{RegistryType, SourceType, StationStatus};
use core_models::keys::registry_entry_business_key;
use core_models::models::RegistryEntryDraft;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{ParseContext, ParseResult, ParsedData};
use uke_ingestor::sources::registry;
use uke_ingestor::{IngestError, Source};

const SHIP: &str = include_str!("fixtures/registry/ship.txt");
const COAST: &str = include_str!("fixtures/registry/coast.txt");
const AIRCRAFT: &str = include_str!("fixtures/registry/aircraft.txt");
const RLOC: &str = include_str!("fixtures/registry/rlok.txt");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot(dataset_id: &str, filename: &str, snapshot_date: NaiveDate) -> Snapshot {
    Snapshot {
        source: Source::Registry,
        dataset_id: dataset_id.to_string(),
        snapshot_date,
        resource_url: format!("https://bip.uke.gov.pl/pliki/{filename}"),
        filename: filename.to_string(),
        format: "pdf".to_string(),
        title: "Wykaz pozwoleń radiowych".to_string(),
        license: "UKE BIP".to_string(),
    }
}

fn context(dataset_id: &str, filename: &str, snapshot_date: NaiveDate) -> ParseContext {
    ParseContext::new(
        snapshot(dataset_id, filename, snapshot_date),
        Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 0)
            .single()
            .expect("valid test timestamp"),
    )
}

fn entries(result: &ParseResult) -> &[RegistryEntryDraft] {
    let ParsedData::Registry(entries) = &result.data else {
        panic!("expected registry entries, got {:?}", result.data);
    };
    entries
}

fn assert_provenance(entry: &RegistryEntryDraft, dataset_id: &str, file: &str, ctx: &ParseContext) {
    assert_eq!(entry.source_type, SourceType::Registry);
    assert_eq!(entry.source_dataset.as_deref(), Some(dataset_id));
    assert_eq!(entry.source_file.as_deref(), Some(file));
    assert_eq!(
        entry.source_url.as_deref(),
        Some(ctx.snapshot.resource_url.as_str())
    );
    assert_eq!(entry.source_license.as_deref(), Some("UKE BIP"));
    assert_eq!(entry.retrieved_at, Some(ctx.now));
}

#[test]
fn parses_ship_fixture() {
    let ctx = context("BIP_SHIP", "statkowe_10_2026.txt", date(2026, 10, 5));
    let result = registry::parse_text(SHIP, "BIP_SHIP", &ctx);

    assert_eq!(result.rows_read, 3);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 3);

    let pas = &entries[0];
    assert_eq!(pas.registry_type, RegistryType::MaritimeShip);
    assert_eq!(pas.name.as_deref(), Some("PAS-74"));
    assert_eq!(pas.callsign.as_deref(), Some("SPG4490"));
    assert_eq!(pas.mmsi, None);
    assert_eq!(pas.atis, None);
    assert_eq!(pas.permit_number, None);
    assert_eq!(pas.valid_to, Some(date(2026, 10, 3)));
    assert_eq!(pas.status, StationStatus::Expired);
    assert_provenance(pas, "BIP_SHIP", "statkowe_10_2026.txt", &ctx);

    let patchan = &entries[1];
    assert_eq!(patchan.registry_type, RegistryType::MaritimeShip);
    assert_eq!(patchan.name.as_deref(), Some("PATCHANKA"));
    assert_eq!(patchan.callsign.as_deref(), Some("SPS3446"));
    assert_eq!(patchan.mmsi.as_deref(), Some("261032820"));
    assert_eq!(patchan.atis, None);
    assert_eq!(patchan.valid_to, Some(date(2026, 10, 4)));
    assert_eq!(patchan.status, StationStatus::Expired);

    let agt = &entries[2];
    assert_eq!(agt.registry_type, RegistryType::MaritimeShip);
    assert_eq!(agt.name.as_deref(), Some("AGT-01"));
    assert_eq!(agt.callsign.as_deref(), Some("SR2488"));
    assert_eq!(agt.mmsi.as_deref(), Some("261182488"));
    assert_eq!(agt.atis.as_deref(), Some("9261182488"));
    assert_eq!(agt.valid_to, Some(date(2026, 10, 10)));
    assert_eq!(agt.status, StationStatus::Active);
}

#[test]
fn parses_coast_fixture() {
    let ctx = context("BIP_COAST", "nadbrzezne_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(COAST, "BIP_COAST", &ctx);

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);

    let coast = &entries[0];
    assert_eq!(coast.registry_type, RegistryType::MaritimeCoast);
    assert_eq!(
        coast.permit_number.as_deref(),
        Some("OGD.WKR.5101.686.2016.2")
    );
    assert_eq!(
        coast.name.as_deref(),
        Some("BCT - Bałtycki Terminal Kontenerowy Spółka z o.o.")
    );
    assert_eq!(coast.callsign, None);
    assert_eq!(coast.mmsi, None);
    assert_eq!(coast.atis, None);
    assert_eq!(coast.aircraft_type, None);
    assert_eq!(coast.frequency_min_hz, None);
    assert_eq!(coast.frequency_max_hz, None);
    assert_eq!(coast.location_name, None);
    assert_eq!(coast.valid_to, Some(date(2026, 10, 14)));
    assert_eq!(coast.status, StationStatus::Active);
    assert_provenance(coast, "BIP_COAST", "nadbrzezne_10_2026.txt", &ctx);
}

#[test]
fn parses_aircraft_fixture() {
    let ctx = context("BIP_AIRCRAFT", "statkowe_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(AIRCRAFT, "BIP_AIRCRAFT", &ctx);

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);

    let aircraft = &entries[0];
    assert_eq!(aircraft.registry_type, RegistryType::AviationAircraft);
    assert_eq!(
        aircraft.permit_number.as_deref(),
        Some("DZC.WML.5101.915.2016.2")
    );
    assert_eq!(
        aircraft.aircraft_type.as_deref(),
        Some("Samolot ultralekki Rotax 912 UL")
    );
    assert_eq!(aircraft.callsign.as_deref(), Some("SPYUR"));
    assert_eq!(aircraft.name, None);
    assert_eq!(aircraft.mmsi, None);
    assert_eq!(aircraft.atis, None);
    assert_eq!(aircraft.valid_to, Some(date(2026, 8, 29)));
    assert_eq!(aircraft.status, StationStatus::Expired);
    assert_provenance(aircraft, "BIP_AIRCRAFT", "statkowe_10_2026.txt", &ctx);
}

#[test]
fn line_registry_parsers_ignore_page_chrome() {
    let header = "Wykaz Nazwa Numer Dokument Rodzaj Decyzja Ważności Użytkownik Częstotliwość Miejscowość Statek Samolot Radiolokacja";
    let cases = [
        ("BIP_SHIP", "3.10.2026 PAS-74 SPG4490", date(2026, 10, 1)),
        (
            "BIP_COAST",
            "OGD.WKR.5101.686.2016.2 14.10.2026 BCT - Bałtycki Terminal Kontenerowy Spółka z o.o.",
            date(2026, 10, 1),
        ),
        (
            "BIP_AIRCRAFT",
            "DZC.WML.5101.915.2016.2 29.08.2026 Samolot ultralekki Rotax 912 UL SPYUR Aktualna Pozwolenie",
            date(2026, 10, 1),
        ),
    ];

    for (dataset_id, record, snapshot_date) in cases {
        let ctx = context(dataset_id, "registry.txt", snapshot_date);
        let text = format!("{header}\n{record}\nStrona 1 z 2\nPage 1 of 2\n1");
        let result = registry::parse_text(&text, dataset_id, &ctx);

        assert_eq!(result.rows_read, 1, "dataset {dataset_id}");
        assert!(
            result.issues.is_empty(),
            "dataset {dataset_id}: {:?}",
            result.issues
        );
        assert_eq!(entries(&result).len(), 1, "dataset {dataset_id}");
    }
}

#[test]
fn parses_rlok_fixture() {
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(RLOC, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);

    let rlok = &entries[0];
    assert_eq!(rlok.registry_type, RegistryType::Radiolocation);
    assert_eq!(
        rlok.permit_number.as_deref(),
        Some("DC.WML.5101.7254.2025.3")
    );
    assert_eq!(
        rlok.name.as_deref(),
        Some("Advanced Protection Systems S.A.")
    );
    assert_eq!(rlok.frequency_min_hz, Some(9_700_000_000));
    assert_eq!(rlok.frequency_max_hz, Some(10_000_000_000));
    assert_eq!(rlok.location_name.as_deref(), Some("Warszawa"));
    assert_eq!(rlok.callsign, None);
    assert_eq!(rlok.valid_to, Some(date(2026, 10, 31)));
    assert_eq!(rlok.status, StationStatus::Active);
    assert_provenance(rlok, "BIP_RLOC", "rlok_10_2026.txt", &ctx);
}

#[test]
fn detects_radionavigation_from_purpose() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A.
stacja RADIONAWIGACYJNA do detekcji
9700-10000 Mhz Warszawa
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].registry_type, RegistryType::Radionavigation);
}

#[test]
fn ignores_radionavigation_in_the_user_name() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 RADIONAWIGACJA Sp. z o.o.
stacja radarowa do detekcji bezzałogowych statków powietrznych
9700-10000 Mhz Warszawa
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].registry_type, RegistryType::Radiolocation);
}

#[test]
fn parses_single_frequency_as_equal_bounds() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A.
stacja radarowa
9700 Mhz Warszawa
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].frequency_min_hz, Some(9_700_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(9_700_000_000));
}

#[test]
fn deduplicates_ship_entries_by_business_key() {
    let text = "\
3.10.2026 PAS-74 SPG4490
3.10.2026   pas-74   spg4490
";
    let ctx = context("BIP_SHIP", "statkowe_10_2026.txt", date(2026, 10, 5));
    let result = registry::parse_text(text, "BIP_SHIP", &ctx);

    assert_eq!(result.rows_read, 2);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let parsed = entries(&result);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].name.as_deref(), Some("PAS-74"));

    // Re-running the parser is idempotent: the same input yields the same keys.
    let rerun = registry::parse_text(text, "BIP_SHIP", &ctx);
    assert_eq!(
        registry_entry_business_key(&parsed[0]),
        registry_entry_business_key(&entries(&rerun)[0])
    );
}

#[test]
fn skips_malformed_ship_lines_with_issues() {
    let text = "\
31.13.2026 BROKEN SHIP
3.10.2026 PAS-74 SPG4490
only-one-token
";
    let ctx = context("BIP_SHIP", "statkowe_10_2026.txt", date(2026, 10, 5));
    let result = registry::parse_text(text, "BIP_SHIP", &ctx);

    assert_eq!(result.rows_read, 3);
    assert_eq!(result.issues.len(), 2);
    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name.as_deref(), Some("PAS-74"));
}

#[test]
fn skips_rlok_records_without_frequency() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A.
stacja radarowa bez częstotliwości
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.issues.len(), 1);
    assert!(entries(&result).is_empty());
}

#[test]
fn limit_counts_records() {
    let mut ctx = context("BIP_SHIP", "statkowe_10_2026.txt", date(2026, 10, 5));
    ctx.limit = Some(2);
    let result = registry::parse_text(SHIP, "BIP_SHIP", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(entries(&result).len(), 2);
}

#[test]
fn parses_text_archive_through_parse() {
    let ctx = context("BIP_SHIP", "statkowe_10_2026.txt", date(2026, 10, 5));
    let archive =
        RawArchive::from_bytes(&ctx.snapshot, Bytes::from_static(SHIP.as_bytes()), u64::MAX)
            .expect("build archive");

    let result = registry::parse(&archive, &ctx).expect("parse archive");
    let entries = entries(&result);
    assert_eq!(result.rows_read, 3);
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries[0].source_file.as_deref(),
        Some("statkowe_10_2026.txt")
    );
}

#[test]
fn rejects_unknown_dataset() {
    let ctx = context("BIP_UNKNOWN", "unknown.txt", date(2026, 10, 5));
    let archive =
        RawArchive::from_bytes(&ctx.snapshot, Bytes::from_static(SHIP.as_bytes()), u64::MAX)
            .expect("build archive");

    let error = registry::parse(&archive, &ctx).expect_err("unknown dataset must fail");
    assert!(matches!(error, IngestError::Parse(_)), "got {error:?}");
    assert!(error.to_string().contains("BIP_UNKNOWN"), "got {error}");
}
