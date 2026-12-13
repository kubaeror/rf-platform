//! Offline OpenCelliD gzip/CSV parser tests. No network and no database.

use std::collections::BTreeSet;

use chrono::DateTime;
use worker_runtime::sources::opencellid;

const FIXTURE: &[u8] = include_bytes!("fixtures/c14a/cells.csv.gz");

fn fixture_report() -> opencellid::ParseReport {
    opencellid::parse_gzip(FIXTURE).expect("fixture is a valid OpenCelliD gzip export")
}

fn cell<'a>(report: &'a opencellid::ParseReport, external_id: &str) -> &'a opencellid::CellSite {
    report
        .cells
        .iter()
        .find(|cell| cell.external_id == external_id)
        .unwrap_or_else(|| panic!("cell {external_id} is present"))
}

#[test]
fn constants_match_the_c14a_contract() {
    assert_eq!(opencellid::SOURCE, "OPENCELLID");
    assert_eq!(
        opencellid::DEFAULT_ENDPOINT,
        "https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz"
    );
    assert_eq!(opencellid::API_KEY_ENV, "OPENCELLID_API_KEY");
    assert_eq!(opencellid::CACHE_REQUEST_KEY, "opencellid:mcc:260");
    assert!(!opencellid::CACHE_REQUEST_KEY.contains("token"));
    assert_eq!(opencellid::USER_AGENT_VALUE, "rf-platform-opencellid/0.1");
    assert_eq!(opencellid::LICENSE, "CC BY-SA 4.0");
    assert_eq!(
        opencellid::ATTRIBUTION,
        "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 \
         (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as \
         published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID."
    );
    assert_eq!(opencellid::MIN_ROWS, 25_000);
    assert_eq!(opencellid::MAX_GZIP_BYTES, 16 * 1024 * 1024);
    assert_eq!(opencellid::MAX_CSV_BYTES, 256 * 1024 * 1024);
    assert_eq!(opencellid::POLAND_ENVELOPE, (13.0, 48.5, 25.0, 56.5));
}

#[test]
fn gzip_fixture_filters_non_260_and_deduplicates_last_wins() {
    let report = fixture_report();
    assert_eq!(report.rows, 10, "ten CSV data rows");
    assert_eq!(report.non_mcc, 1, "one MCC 262 row is filtered");
    assert_eq!(report.duplicates, 1, "the duplicate GSM row is collapsed");
    assert_eq!(report.invalid_radio, 0);
    assert_eq!(report.malformed, 0);
    assert_eq!(report.cells.len(), 8, "eight unique MCC-260 cells");
}

#[test]
fn composite_ids_cover_every_radio_and_include_unit_only_when_present() {
    let report = fixture_report();
    let id = |value: &str| cell(&report, value).external_id.as_str();

    assert_eq!(id("GSM:260:1:12345:6789"), "GSM:260:1:12345:6789");
    assert_eq!(
        id("UMTS:260:2:22001:33001:123"),
        "UMTS:260:2:22001:33001:123"
    );
    assert_eq!(id("LTE:260:6:40001:50001:321"), "LTE:260:6:40001:50001:321");
    assert_eq!(id("NR:260:7:60001:70001:77"), "NR:260:7:60001:70001:77");
    assert_eq!(id("CDMA:260:3:17001:18001"), "CDMA:260:3:17001:18001");
    assert_eq!(id("GSM:260:1:12346:6790"), "GSM:260:1:12346:6790");

    assert!(
        !report
            .cells
            .iter()
            .any(|cell| cell.external_id.contains(":262:")),
        "no MCC 262 row survives"
    );

    let radios: BTreeSet<&str> = report
        .cells
        .iter()
        .map(|cell| cell.radio.as_str())
        .collect();
    assert_eq!(radios, BTreeSet::from(["CDMA", "GSM", "LTE", "NR", "UMTS"]));
}

#[test]
fn duplicate_row_keeps_the_last_payload() {
    let report = fixture_report();
    let gsm = cell(&report, "GSM:260:1:12345:6789");
    assert_eq!(gsm.range_m, Some(1600));
    assert_eq!(gsm.samples, Some(15));
    assert_eq!(gsm.location, Some((19.9450, 50.0650)));
    assert_eq!(
        gsm.first_seen_at,
        DateTime::from_timestamp(1_577_836_800, 0)
    );
    assert_eq!(gsm.updated_at, DateTime::from_timestamp(1_764_982_300, 0));
}

#[test]
fn invalid_coordinates_keep_the_row_without_a_location() {
    let report = fixture_report();
    let invalid = cell(&report, "LTE:260:6:40002:50002:322");
    assert_eq!(
        invalid.location, None,
        "a row outside the Poland envelope keeps location NULL"
    );

    let valid = cell(&report, "LTE:260:6:40001:50001:321");
    assert_eq!(valid.location, Some((18.6466, 54.3520)));
}

#[test]
fn csv_columns_map_to_mcc_mnc_lac_cid_unit_range_samples_and_epochs() {
    let report = fixture_report();
    let umts = cell(&report, "UMTS:260:2:22001:33001:123");

    assert_eq!(umts.radio, "UMTS");
    assert_eq!(umts.mcc, 260);
    assert_eq!(umts.mnc, 2);
    assert_eq!(umts.lac, 22001);
    assert_eq!(umts.cid, 33001);
    assert_eq!(umts.pci_psc, Some(123));
    assert_eq!(umts.location, Some((21.0122, 52.2297)));
    assert_eq!(umts.range_m, Some(800));
    assert_eq!(umts.samples, Some(7));
    assert_eq!(
        umts.first_seen_at,
        DateTime::from_timestamp(1_609_459_200, 0)
    );
    assert_eq!(umts.updated_at, DateTime::from_timestamp(1_764_982_200, 0));
}

#[test]
fn raw_is_the_compact_sanitized_csv_row() {
    let report = fixture_report();
    let gsm = cell(&report, "GSM:260:1:12345:6789");
    let raw = gsm.raw.as_str().expect("raw is a compact JSON string");
    let fields: Vec<&str> = raw.split(',').collect();
    assert_eq!(fields.len(), 14, "all fourteen CSV fields are retained");
    assert_eq!(fields[0], "GSM");
    assert_eq!(fields[1], "260");
    assert_eq!(fields[2], "1");
    assert_eq!(fields[3], "12345");
    assert_eq!(fields[4], "6789");
    assert!(
        !raw.to_ascii_lowercase().contains("token"),
        "raw carries the CSV row only, never the download token"
    );
}

#[test]
fn header_present_export_is_accepted_and_the_header_is_skipped() {
    let csv = opencellid::decode_payload(FIXTURE).unwrap();
    let with_header = [opencellid::CSV_HEADER.as_bytes(), b"\n", &csv].concat();
    let report = opencellid::parse_csv(&with_header).unwrap();
    assert_eq!(report.rows, 10, "the header is not counted as a data row");
    assert_eq!(report.non_mcc, 1);
    assert_eq!(report.duplicates, 1);
    assert_eq!(report.cells.len(), 8);
}

#[test]
fn exact_headers_are_required_when_a_header_is_present() {
    let csv = opencellid::decode_payload(FIXTURE).unwrap();
    let drifted_header = opencellid::CSV_HEADER.replacen("radio,mcc", "radio_type,mcc", 1);
    let drifted = [drifted_header.as_bytes(), b"\n", &csv].concat();
    let error = opencellid::parse_csv(&drifted).expect_err("header drift is fatal");
    let message = format!("{error:#}");
    assert!(
        message.to_ascii_lowercase().contains("header"),
        "unexpected error: {message}"
    );
}

#[test]
fn rows_with_unknown_radio_or_wrong_column_count_are_skipped() {
    let unknown_radio = format!(
        "{}\nWIFI,260,1,1,1,,19.0,50.0,100,1,1,1577836800,1764982200,0\n\
         LTE,260,1,1,2,1,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(unknown_radio.as_bytes()).unwrap();
    assert_eq!(report.invalid_radio, 1);
    assert_eq!(report.cells.len(), 1);

    // The 2026 export mixes 14-column rows with 13-column rows that omit the
    // deprecated trailing averageSignal; valid coordinates make the omission
    // safe to pad.
    let thirteen_columns = format!(
        "{}\nGSM,260,1,1,1,,19.0,50.0,100,1,1,1577836800,1764982200\n\
         LTE,260,1,1,2,1,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(thirteen_columns.as_bytes()).unwrap();
    assert_eq!(report.thirteen_column, 1);
    assert_eq!(report.malformed, 0);
    assert_eq!(report.cells.len(), 2);

    // The other 13-column variant omits the middle `unit` column; insert it at
    // the standard position and keep the same coordinates.
    let missing_unit = format!(
        "{}\nGSM,260,1,1,10,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(missing_unit.as_bytes()).unwrap();
    assert_eq!(report.thirteen_column, 1);
    assert_eq!(report.malformed, 0);
    assert_eq!(report.cells.len(), 1);
    assert_eq!(report.cells[0].external_id, "GSM:260:1:1:10");
    assert!(report.cells[0].location.is_some());

    // The 2026 export also uses `-1` for an unknown PSC/PCI. That is a valid
    // cell without a unit component, not a malformed row.
    let unknown_unit = format!(
        "{}\nGSM,260,1,1,11,-1,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(unknown_unit.as_bytes()).unwrap();
    assert_eq!(report.malformed, 0);
    assert_eq!(report.malformed_reasons.get("unit"), None);
    assert_eq!(report.cells.len(), 1);
    assert_eq!(report.cells[0].external_id, "GSM:260:1:1:11");
    assert_eq!(report.cells[0].pci_psc, None);

    // A genuinely short row or a shifted one with unusable coordinates is
    // still rejected rather than silently shifting unit/lon/lat.
    let short_row = format!(
        "{}\nGSM,260,1,1,1,,19.0,50.0,100,1,1,1577836800\n\
         LTE,260,1,1,2,1,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(short_row.as_bytes()).unwrap();
    assert_eq!(report.malformed, 1);
    assert_eq!(report.malformed_lengths.get(&12), Some(&1));
    assert_eq!(report.malformed_reasons.get("layout"), Some(&1));
    assert_eq!(report.cells.len(), 1);
    assert_eq!(report.malformed_reasons.get("layout"), Some(&1));

    let invalid_lac = format!(
        "{}\nGSM,260,1,-1,1,,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    let report = opencellid::parse_csv(invalid_lac.as_bytes()).unwrap();
    assert_eq!(report.malformed, 1);
    assert_eq!(report.malformed_reasons.get("lac"), Some(&1));
    assert_eq!(report.malformed_examples.get("lac").map(Vec::len), Some(1));
}

#[test]
fn poland_envelope_is_inclusive() {
    let row = |lon: &str, lat: &str, cell: &str| {
        format!("LTE,260,1,1,{cell},1,{lon},{lat},100,1,1,1577836800,1764982200,0")
    };
    let csv = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        opencellid::CSV_HEADER,
        row("13.0", "48.5", "1"),
        row("25.0", "56.5", "2"),
        row("12.9999", "48.5", "3"),
        row("25.0001", "56.5", "4"),
    );
    let report = opencellid::parse_csv(csv.as_bytes()).unwrap();
    assert_eq!(
        report.cells.len(),
        4,
        "invalid coordinates never drop a row"
    );
    let location = |cell_id: &str| {
        report
            .cells
            .iter()
            .find(|cell| cell.external_id == format!("LTE:260:1:1:{cell_id}:1"))
            .unwrap()
            .location
    };
    assert_eq!(location("1"), Some((13.0, 48.5)));
    assert_eq!(location("2"), Some((25.0, 56.5)));
    assert_eq!(location("3"), None);
    assert_eq!(location("4"), None);
}

#[test]
fn missing_api_key_fails_with_a_clear_message_and_never_echoes_a_token() {
    let error = opencellid::api_key_from_lookup(|_| None).expect_err("missing key must fail");
    assert_eq!(
        format!("{error:#}"),
        "OPENCELLID_API_KEY is not set",
        "the missing-key error is explicit"
    );

    let error =
        opencellid::api_key_from_lookup(|_| Some("   ".to_string())).expect_err("blank is missing");
    assert_eq!(format!("{error:#}"), "OPENCELLID_API_KEY is not set");

    let key = opencellid::api_key_from_lookup(|name| {
        assert_eq!(name, "OPENCELLID_API_KEY");
        Some("  fixture-token  ".to_string())
    })
    .unwrap();
    assert_eq!(key, "fixture-token");
}

#[test]
fn download_url_carries_the_token_and_forces_the_poland_mcc_file() {
    let url = opencellid::build_download_url(
        "https://opencellid.org/ocid/downloads?type=full&file=world.csv.gz",
        "fixture-token",
    )
    .unwrap();
    assert_eq!(url.scheme(), "https");
    assert_eq!(url.host_str(), Some("opencellid.org"));
    assert_eq!(url.path(), "/ocid/downloads");

    let pairs: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs.get("type").map(String::as_str), Some("mcc"));
    assert_eq!(pairs.get("file").map(String::as_str), Some("260.csv.gz"));
    assert_eq!(
        pairs.get("token").map(String::as_str),
        Some("fixture-token")
    );
}

#[test]
fn endpoint_validation_only_allows_opencellid_or_loopback() {
    assert!(opencellid::validate_endpoint(opencellid::DEFAULT_ENDPOINT).is_ok());
    assert!(opencellid::validate_endpoint("http://127.0.0.1:8080/ocid/downloads?type=mcc").is_ok());
    assert!(opencellid::validate_endpoint("http://opencellid.org/ocid/downloads").is_err());
    assert!(opencellid::validate_endpoint("https://example.invalid/ocid/downloads").is_err());
}

#[test]
fn snapshot_guard_requires_twenty_five_thousand_rows_and_half_of_active() {
    let short = opencellid::ensure_complete(24_999, 0).expect_err("24,999 is below the floor");
    assert!(format!("{short:#}").contains("25000"));

    assert!(opencellid::ensure_complete(25_000, 0).is_ok());
    assert!(opencellid::ensure_complete(25_000, 50_000).is_ok());

    let collapsed =
        opencellid::ensure_complete(25_000, 50_001).expect_err("below half of active fails");
    assert!(format!("{collapsed:#}").contains("half"));
}

#[test]
fn corrupt_and_truncated_gzip_payloads_are_rejected() {
    let mut truncated = FIXTURE.to_vec();
    truncated.truncate(FIXTURE.len() / 2);
    let error = opencellid::decode_payload(&truncated).expect_err("truncated gzip must fail");
    assert!(
        format!("{error:#}")
            .to_ascii_lowercase()
            .contains("decompress"),
        "unexpected error: {error:#}"
    );

    let mut corrupt = FIXTURE.to_vec();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xff;
    let error = opencellid::decode_payload(&corrupt).expect_err("corrupt gzip must fail");
    assert!(
        format!("{error:#}")
            .to_ascii_lowercase()
            .contains("decompress"),
        "unexpected error: {error:#}"
    );
}

#[test]
fn gzip_and_decompressed_size_caps_are_enforced() {
    let compressed = opencellid::decode_payload_with_limits(FIXTURE, 100, 1_000_000)
        .expect_err("compressed cap must reject");
    assert!(format!("{compressed:#}").contains("compressed"));

    let decompressed = opencellid::decode_payload_with_limits(FIXTURE, 1_000_000, 10)
        .expect_err("decompressed cap must reject");
    assert!(format!("{decompressed:#}").contains("decompressed"));

    let plain = format!(
        "{}\nLTE,260,1,1,1,1,19.0,50.0,100,1,1,1577836800,1764982200,0\n",
        opencellid::CSV_HEADER
    );
    assert_eq!(
        opencellid::decode_payload(plain.as_bytes()).unwrap(),
        plain.as_bytes(),
        "an already-decompressed CSV body is accepted"
    );
}
