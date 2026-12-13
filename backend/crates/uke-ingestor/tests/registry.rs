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
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParseResult, ParsedData};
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
fn parses_rlok_frequency_list_wrapped_around_the_date_line() {
    // Real layout: the frequency numbers are printed above the date line and
    // the unit below it.
    let text = "\
                                                                                                         2780, 2800, 2820, 2840
 8.01.2034 DC.WML.5101.5997.2023.4    Polska Agencja Żeglugi Powietrznej   do kontroli zbliżania                                   Myszkowice
                                                                                                         MHz
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 4);
    let frequencies: Vec<Option<i64>> =
        entries.iter().map(|entry| entry.frequency_min_hz).collect();
    assert_eq!(
        frequencies,
        [
            Some(2_780_000_000),
            Some(2_800_000_000),
            Some(2_820_000_000),
            Some(2_840_000_000),
        ]
    );
    for entry in entries {
        assert_eq!(
            entry.name.as_deref(),
            Some("Polska Agencja Żeglugi Powietrznej")
        );
        assert_eq!(entry.location_name.as_deref(), Some("Myszkowice"));
    }
}

#[test]
fn parses_rlok_semicolon_list_wrapped_around_the_date_line() {
    // Real layout: the first half of the list is above the date line and the
    // second half, with the unit, below it.
    let text = "\
                                                                                                         2761,66; 2777,66;
17.04.2035 DC.WML.5101.2621.2025.2    Polska Agencja Żeglugi Powietrznej   radar pierwotny                                         Zabierzów
                                                                                                         2798,99; 2820,33 MHz
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 4);
    let frequencies: Vec<Option<i64>> =
        entries.iter().map(|entry| entry.frequency_min_hz).collect();
    assert_eq!(
        frequencies,
        [
            Some(2_761_660_000),
            Some(2_777_660_000),
            Some(2_798_990_000),
            Some(2_820_330_000),
        ]
    );
    for entry in entries {
        assert_eq!(
            entry.name.as_deref(),
            Some("Polska Agencja Żeglugi Powietrznej")
        );
        assert_eq!(entry.location_name.as_deref(), Some("Zabierzów"));
    }
}

#[test]
fn parses_rlok_thousands_list_wrapped_around_the_date_line() {
    // Real layout: `15` ends the line above and `575 MHz` starts the line
    // below, so the wrapped fragments must be joined before parsing.
    let text = "\
                                                                                                               15 425, 15 475, 15 525, 15
23.09.2036 DC.WLA.5101.353.2026.7    Polskie Zakłady Lotnicze Sp. z o. o.   wydziału prób w locie i części                                Mielec
                                                                                                               575 MHz
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 4);
    let frequencies: Vec<Option<i64>> =
        entries.iter().map(|entry| entry.frequency_min_hz).collect();
    assert_eq!(
        frequencies,
        [
            Some(15_425_000_000),
            Some(15_475_000_000),
            Some(15_525_000_000),
            Some(15_575_000_000),
        ]
    );
    for entry in entries {
        assert_eq!(
            entry.name.as_deref(),
            Some("Polskie Zakłady Lotnicze Sp. z o. o.")
        );
        assert_eq!(entry.location_name.as_deref(), Some("Mielec"));
    }
}

#[test]
fn does_not_treat_digit_prefixed_names_or_purposes_as_frequencies() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 3Bird K.Gajko J.Ksepko sp. j. badania 5G
31.10.2026 DC.WML.5101.7255.2025.3 Nr 2 S.A. stacja radarowa
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    assert_eq!(result.issues.len(), 2);
    for issue in &result.issues {
        assert_eq!(issue.severity, IssueSeverity::Warning);
        assert!(issue.message.contains("no frequency"));
    }

    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry.frequency_min_hz, None);
        assert_eq!(entry.frequency_max_hz, None);
    }
}

#[test]
fn parses_single_compact_bare_frequency() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 9410 Gdynia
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
    assert_eq!(entries[0].frequency_min_hz, Some(9_410_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(9_410_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Gdynia"));
}

#[test]
fn wrapped_frequency_attaches_to_a_date_line_starting_with_3bird() {
    let text = "\
                                                                                                         2780, 2800, 2820, 2840
 8.01.2034 DC.WML.5101.5997.2023.4    3Bird K.Gajko J.Ksepko sp. j.   do kontroli zbliżania                                   Myszkowice
                                                                                                         MHz
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 4);
    for entry in entries {
        assert_eq!(entry.name.as_deref(), Some("3Bird K.Gajko J.Ksepko sp. j."));
        assert_eq!(entry.location_name.as_deref(), Some("Myszkowice"));
    }
}

#[test]
fn parses_a_wrapped_bare_single_frequency_above_the_date_line() {
    // The frequency cell wrapped to a line of its own, so the standalone
    // number must be captured before the page-number check drops it.
    let text = "\
                                                                                                         9410
31.10.2026 DC.WML.5101.7254.2025.3    Advanced Protection Systems S.A.   stacja radarowa do detekcji           Gdynia
1
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].frequency_min_hz, Some(9_410_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(9_410_000_000));
    assert_eq!(
        entries[0].name.as_deref(),
        Some("Advanced Protection Systems S.A.")
    );
    assert_eq!(entries[0].location_name.as_deref(), Some("Gdynia"));
}

#[test]
fn page_number_footers_are_not_treated_as_wrapped_frequencies() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 9170 MHz Warszawa
2
Wykaz Nazwa Numer Dokument Rodzaj Decyzja Ważności Użytkownik Częstotliwość Miejscowość
31.10.2026 DC.WML.5101.7255.2025.3 Other User stacja radarowa 9700 MHz Gdynia
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "a footer must not become the next record's leading frequency: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].frequency_min_hz, Some(9_170_000_000));
    assert_eq!(entries[1].frequency_min_hz, Some(9_700_000_000));
}

#[test]
fn page_number_directly_above_a_date_line_is_not_a_frequency() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 9170 MHz Warszawa
2
31.10.2026 DC.WML.5101.7255.2025.3 Other User stacja radarowa 9700 MHz Gdynia
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "a footer must not become a leading frequency: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].frequency_min_hz, Some(9_170_000_000));
    assert_eq!(entries[1].frequency_min_hz, Some(9_700_000_000));
}

#[test]
fn page_number_directly_above_a_frequency_less_record_is_still_a_footer() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 9170 MHz Warszawa
2
31.10.2026 DC.WML.5101.7255.2025.3 Other User stacja radarowa Gdynia
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].frequency_min_hz, Some(9_170_000_000));
    assert_eq!(
        entries[1].frequency_min_hz, None,
        "page number 2 must not import as a 2 MHz frequency"
    );
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("no frequency"),
        "issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn prefers_the_date_line_frequency_over_a_later_purpose_mention() {
    // Real MOLFAR block: the purpose below the date line repeats the band.
    let text = "\
                                                                        Zezwolenie na czasowe używanie
                                                                        urządzenia radiowego nadawczo-
                                                                        odbiorczego, w celu
                                     MOLFAR DEFENCE TECHNOLOGIES        przeprowadzenia badań, testów lub
31.12.2026 DC.WLA.5104.8.2026.4                                                                               1327,5 - 1372,5 MHz   Przasnysz
                                     spółka z o. o.                     eksperymentów w zakresie
                                                                        częstotliwości
                                                                        1327,5 – 1372,5 MHz w służbie
                                                                        radiokomunikacyjnej radiolokalizacji.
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
    assert_eq!(entries[0].frequency_min_hz, Some(1_327_500_000));
    assert_eq!(entries[0].frequency_max_hz, Some(1_372_500_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Przasnysz"));
    assert!(entries[0].name.is_none(), "name was {:?}", entries[0].name);
}

#[test]
fn date_line_bare_frequency_wins_over_a_later_purpose_range() {
    // Real Ustka row: `9410` is in the frequency column on the date line while
    // the next record's carrier text repeats a `9140-9200 MHz` range later in
    // the joined body.
    let text = "\
                                                                       Stacja Radarowa Krajowego Systemu
 2.12.2030 DC.WLA.5101.684.2026.4   Urząd Morski w Słupsku                                               9410                Ustka
                                                                       Bezpieczeństwa Morskiego
                                                                       Stacja Radarowa Krajowego Systemu 9140-9200 MHz;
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
    assert_eq!(entries[0].name.as_deref(), Some("Urząd Morski w Słupsku"));
    assert_eq!(entries[0].frequency_min_hz, Some(9_410_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(9_410_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Ustka"));
}

#[test]
fn parses_low_band_bare_frequency_in_a_layout_column() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3    Advanced Protection Systems S.A.   stacja radarowa                                      433                Gdynia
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
    assert_eq!(
        entries[0].name.as_deref(),
        Some("Advanced Protection Systems S.A.")
    );
    assert_eq!(entries[0].frequency_min_hz, Some(433_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(433_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Gdynia"));
}

#[test]
fn ignores_a_fragment_above_a_record_that_has_its_own_frequency() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 9170 MHz Warszawa
9438 MHz
31.10.2026 DC.WML.5101.7255.2025.3 Other User stacja radarowa 9700 MHz Gdynia
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0]
            .message
            .contains("ignored a frequency fragment")
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].frequency_min_hz, Some(9_170_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Warszawa"));
    assert_eq!(entries[1].frequency_min_hz, Some(9_700_000_000));
    assert_eq!(entries[1].location_name.as_deref(), Some("Gdynia"));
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
    assert_eq!(result.rows_skipped, 2, "two malformed source rows");
    assert_eq!(result.issues.len(), 2);
    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name.as_deref(), Some("PAS-74"));
}

#[test]
fn imports_rlok_records_without_frequency_with_warning() {
    let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A.
stacja radarowa bez częstotliwości
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(result.issues[0].message.contains("no frequency"));

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].frequency_min_hz, None);
    assert_eq!(entries[0].frequency_max_hz, None);
    assert_eq!(
        entries[0].name.as_deref(),
        Some("Advanced Protection Systems S.A.")
    );
    assert_eq!(
        entries[0].permit_number.as_deref(),
        Some("DC.WML.5101.7254.2025.3")
    );
    assert_eq!(entries[0].registry_type, RegistryType::Radiolocation);
}

#[test]
fn parses_rlok_no_unit_frequency_list_as_mhz() {
    // Real row: Kongsberg Maritime Poland, Szczecin.
    let text = "\
31.12.2028 DC.WML.5101.5397.2024.10 Kongsberg Maritime Poland Sp. z o.o. Stacja radarowa 3035, 3050, 9410 Szczecin
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 3);
    let frequencies: Vec<(Option<i64>, Option<i64>)> = entries
        .iter()
        .map(|entry| (entry.frequency_min_hz, entry.frequency_max_hz))
        .collect();
    assert_eq!(
        frequencies,
        [
            (Some(3_035_000_000), Some(3_035_000_000)),
            (Some(3_050_000_000), Some(3_050_000_000)),
            (Some(9_410_000_000), Some(9_410_000_000)),
        ]
    );
    for entry in entries {
        assert_eq!(
            entry.name.as_deref(),
            Some("Kongsberg Maritime Poland Sp. z o.o.")
        );
        assert_eq!(
            entry.permit_number.as_deref(),
            Some("DC.WML.5101.5397.2024.10")
        );
        assert_eq!(entry.location_name.as_deref(), Some("Szczecin"));
        assert_eq!(entry.registry_type, RegistryType::Radiolocation);
        assert_eq!(entry.valid_to, Some(date(2028, 12, 31)));
    }
}

#[test]
fn parses_rlok_decimal_comma_range() {
    // Real row: MOLFAR DEFENCE TECHNOLOGIES, Przasnysz.
    let text = "\
31.12.2026 DC.WLA.5104.8.2026.4 MOLFAR DEFENCE TECHNOLOGIES spółka z o. o. Zezwolenie na czasowe używanie urządzenia radiowego 1327,5 - 1372,5 MHz Przasnysz
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].name.as_deref(),
        Some("MOLFAR DEFENCE TECHNOLOGIES spółka z o. o.")
    );
    assert_eq!(entries[0].frequency_min_hz, Some(1_327_500_000));
    assert_eq!(entries[0].frequency_max_hz, Some(1_372_500_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Przasnysz"));
}

#[test]
fn parses_rlok_ghz_range() {
    // Real row: Port Lotniczy "Rzeszów-Jasionka", Jasionka.
    let text = "\
18.12.2028 DZC.WML.5101.3146.2018.5 Port Lotniczy \"Rzeszów-Jasionka\" Sp. z o.o. radar perymetryczny do ochrony lotniska 76,35-76,67 GHz Jasionka
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].name.as_deref(),
        Some("Port Lotniczy \"Rzeszów-Jasionka\" Sp. z o.o.")
    );
    assert_eq!(entries[0].frequency_min_hz, Some(76_350_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(76_670_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Jasionka"));
}

#[test]
fn parses_rlok_multiple_units_in_one_list() {
    // Real row: Urząd Morski w Szczecinie, Stepnica.
    let text = "\
30.06.2029 DC.WML.5101.1581.2019.2 Urząd Morski w Szczecinie stacja Krajowego Systemu Bezpieczeństwa Morskiego 9170 MHz, 9438 MHz Stepnica
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].frequency_min_hz, entries[0].frequency_max_hz);
    assert_eq!(entries[0].frequency_min_hz, Some(9_170_000_000));
    assert_eq!(entries[1].frequency_min_hz, Some(9_438_000_000));
    for entry in entries {
        assert_eq!(entry.name.as_deref(), Some("Urząd Morski w Szczecinie"));
        assert_eq!(entry.location_name.as_deref(), Some("Stepnica"));
    }
}

#[test]
fn parses_rlok_semicolon_separated_frequency_list() {
    // Real row: Polska Agencja Żeglugi Powietrznej, Zabierzów.
    let text = "\
17.04.2035 DC.WML.5101.2621.2025.2 Polska Agencja Żeglugi Powietrznej radar pierwotny 2761,66; 2777,66; 2798,99; 2820,33 MHz Zabierzów
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 4);
    let frequencies: Vec<(Option<i64>, Option<i64>)> = entries
        .iter()
        .map(|entry| (entry.frequency_min_hz, entry.frequency_max_hz))
        .collect();
    assert_eq!(
        frequencies,
        [
            (Some(2_761_660_000), Some(2_761_660_000)),
            (Some(2_777_660_000), Some(2_777_660_000)),
            (Some(2_798_990_000), Some(2_798_990_000)),
            (Some(2_820_330_000), Some(2_820_330_000)),
        ]
    );
    for entry in entries {
        assert_eq!(
            entry.name.as_deref(),
            Some("Polska Agencja Żeglugi Powietrznej")
        );
        assert_eq!(entry.location_name.as_deref(), Some("Zabierzów"));
    }
}

#[test]
fn parses_rlok_frequency_and_location_on_separate_lines() {
    // Real row: 3Bird, Radom.
    let text = "\
11.08.2027 DC.WLA.5101.172.2026.3 3Bird K.Gajko J.Ksepko sp. j.
Badania ornitologiczne z wykorzystaniem radaru ornitologicznego
9650 MHz Radom
";
    let ctx = context("BIP_RLOC", "rlok_10_2026.txt", date(2026, 10, 1));
    let result = registry::parse_text(text, "BIP_RLOC", &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let entries = entries(&result);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].frequency_min_hz, Some(9_650_000_000));
    assert_eq!(entries[0].frequency_max_hz, Some(9_650_000_000));
    assert_eq!(entries[0].location_name.as_deref(), Some("Radom"));
    assert_eq!(
        entries[0].name.as_deref(),
        Some("3Bird K.Gajko J.Ksepko sp. j.")
    );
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

#[test]
fn joins_wrapped_aircraft_type_and_callsign_lines() {
    let text = "\
DZC.WML.5101.1308.2016.2 22.11.2016 21.11.2026
Śmigłowiec Airbus Helicopters
SPGRY Aktualna Pozwolenie
DZC.WML.5101.1363.2016.2 29.11.2016 28.11.2026 Samolot Beechcraft B200GT SPKKS Aktualna Pozwolenie
";
    let ctx = context("BIP_AIRCRAFT", "stacje_pokladowe.txt", date(2026, 11, 17));
    let result = registry::parse_text(text, "BIP_AIRCRAFT", &ctx);

    assert_eq!(result.rows_read, 2);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let entries = entries(&result);
    assert_eq!(entries.len(), 2);

    assert_eq!(
        entries[0].permit_number.as_deref(),
        Some("DZC.WML.5101.1308.2016.2")
    );
    assert_eq!(
        entries[0].aircraft_type.as_deref(),
        Some("Śmigłowiec Airbus Helicopters")
    );
    assert_eq!(entries[0].callsign.as_deref(), Some("SPGRY"));

    assert_eq!(
        entries[1].aircraft_type.as_deref(),
        Some("Samolot Beechcraft B200GT")
    );
    assert_eq!(entries[1].callsign.as_deref(), Some("SPKKS"));
}

#[test]
fn joins_wrapped_ship_name_before_the_dated_row() {
    let text = "\
Znak wywoławczy
Ważna do Nazwa statku              statek            MMSI      ATIS
 1.12.2026 DIABEŁEK                SPG3024           261011860
           SKUTER WODNY YAMAHA EX
 7.08.2035 LIMITED                  SPG6262           261009420
";
    let ctx = context("BIP_SHIP", "stacje_statkowe_12_2026.txt", date(2026, 12, 1));
    let result = registry::parse_text(text, "BIP_SHIP", &ctx);

    assert_eq!(result.rows_read, 2);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let entries = entries(&result);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name.as_deref(), Some("DIABEŁEK"));
    assert_eq!(
        entries[1].name.as_deref(),
        Some("SKUTER WODNY YAMAHA EX LIMITED")
    );
    assert_eq!(entries[1].callsign.as_deref(), Some("SPG6262"));
    assert_eq!(entries[1].mmsi.as_deref(), Some("261009420"));
}
