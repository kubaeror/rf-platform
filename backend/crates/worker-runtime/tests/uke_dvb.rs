//! Parser and merge fixtures for the UKE DVB-T/T2 permit source (Phase C11b).
//!
//! The full fixture is the 2026-11-30 dataset-994 ZIP (`pozwolenia_ntc_r` and
//! `pozwolenia_ntc_h`, snapshot 2026-11-26). The edge fixtures are derived from
//! the same header and add MUX8 VHF, MUXL, MUX Litwa, both experiments, a full
//! and a partial revocation, duplicate antenna rows, and invalid coordinates.

use chrono::NaiveDate;
use worker_runtime::sources::uke_dvb::{
    MergedSnapshot, PROFILE, TransmitterDraft, merge_reports, normalize_voivodeship, parse_csv,
    parse_zip, select_latest_resource,
};

const FULL_ZIP: &[u8] = include_bytes!("fixtures/phase_c11b/dvb.zip");
const EDGE_R: &[u8] = include_bytes!("fixtures/phase_c11b/dvb_edge_r.csv");
const EDGE_H: &[u8] = include_bytes!("fixtures/phase_c11b/dvb_edge_h.csv");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn as_of() -> NaiveDate {
    date(2026, 12, 5)
}

fn find_decision<'a>(snapshot: &'a MergedSnapshot, decision: &str) -> &'a TransmitterDraft {
    snapshot
        .transmitters
        .iter()
        .find(|row| row.decision_number == decision)
        .unwrap_or_else(|| panic!("decision {decision} is missing"))
}

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        use std::io::Write;
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn replace_text(haystack: &[u8], needle: &str, replacement: &str) -> Vec<u8> {
    let text = encoding_rs::WINDOWS_1250.decode(haystack).0.into_owned();
    assert!(text.contains(needle), "fixture does not contain {needle:?}");
    let replaced = text.replacen(needle, replacement, 1);
    let (bytes, _, _) = encoding_rs::WINDOWS_1250.encode(&replaced);
    bytes.into_owned()
}

#[test]
fn parses_cp1250_dms_and_the_full_snapshot_counts() {
    let snapshot = parse_zip(FULL_ZIP, as_of()).expect("the researched DVB ZIP must parse");

    assert_eq!(snapshot.source_rows, 731);
    assert_eq!(snapshot.networks.len(), 14);
    assert_eq!(snapshot.multiplexes.len(), 94);
    assert_eq!(snapshot.sites.len(), 632);
    // 634 active (site, mux, class) groups + 4 expired-only groups = 638
    // groups; 16 antenna rows in active groups produce 654 selected
    // transmitters, of which 650 are current. Excluding the 5G network gives
    // the DVB-visible 13 networks / 629 sites / 647 current transmitters used
    // by Task 4.
    assert_eq!(snapshot.transmitters.len(), 654);
    assert_eq!(
        snapshot
            .transmitters
            .iter()
            .filter(|row| row.is_current)
            .count(),
        650
    );
    assert_eq!(snapshot.skipped_invalid, 0);

    // Eight decisions appear twice in `_h` with different validity windows.
    // The latest window wins and superseded versions are not transmitters.
    let superseded: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.decision_number == "DC.WRT.5101.266.2021.2")
        .collect();
    assert_eq!(superseded.len(), 1);
    assert_eq!(superseded[0].site_external_id, "870017");
    assert_eq!(superseded[0].valid_from, Some(date(2022, 5, 23)));
    assert_eq!(superseded[0].valid_to, Some(date(2031, 3, 24)));

    // MUX8 is VHF 7 MHz DVB-T/T2, not an 8 MHz UHF DVB-T2 multiplex.
    let mux8 = find_decision(&snapshot, "DC.WRT.5101.628.2024.3");
    assert_eq!(mux8.site_external_id, "2266928");
    assert_eq!(mux8.network_key, "dvb:mux8");
    assert_eq!(mux8.mux_key, "dvb:mux8:7");
    assert_eq!(mux8.frequency_hz, 191_500_000);
    assert_eq!(mux8.bandwidth_hz, 7_000_000);
    assert_eq!(mux8.system, "DVB-T/T2");
    assert_eq!(mux8.erp_watts, Some(25_000.0));
    assert_eq!(mux8.erp_dbw, Some(43.98));
    assert!(mux8.is_current);

    let mux8_network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:mux8")
        .expect("MUX8 network");
    assert_eq!(mux8_network.label, "MUX8");
    assert_eq!(mux8_network.standard, "DVB-T/T2");
    assert_eq!(mux8_network.scope, "national");
    assert!(!mux8_network.is_experimental);
    let mux8_rows: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.network_key == "dvb:mux8")
        .collect();
    assert_eq!(mux8_rows.len(), 75);
    assert_eq!(
        mux8_rows
            .iter()
            .filter(|row| row.system == "DVB-T/T2")
            .count(),
        74
    );
    assert_eq!(
        mux8_rows
            .iter()
            .filter(|row| row.system == "DVB-T2")
            .count(),
        1
    );
    assert!(mux8_rows.iter().all(|row| row.bandwidth_hz == 7_000_000));

    // UHF multiplexes stay on the 8 MHz raster.
    let mux3 = find_decision(&snapshot, "DC.WRT.5101.303.2024.2");
    assert_eq!(mux3.mux_key, "dvb:mux3:29");
    assert_eq!(mux3.frequency_hz, 538_000_000);
    assert_eq!(mux3.bandwidth_hz, 8_000_000);
    assert_eq!(mux3.system, "DVB-T2");
    let mux3_network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:mux3")
        .unwrap();
    assert_eq!(mux3_network.standard, "DVB-T2");

    // DVB-T is preserved as its own canonical system and standard.
    let litwa = find_decision(&snapshot, "DC.WRT.5101.258.2020.3");
    assert_eq!(litwa.network_key, "dvb:mux-litwa");
    assert_eq!(litwa.system, "DVB-T");
    let litwa_network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:mux-litwa")
        .unwrap();
    assert_eq!(litwa_network.scope, "cross_border");
    assert_eq!(litwa_network.standard, "DVB-T");

    // Local MUXL networks and the experimental multiplexes are flagged.
    let local = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:muxl1")
        .unwrap();
    assert_eq!(local.scope, "local");
    assert!(!local.is_experimental);

    let five_g = find_decision(&snapshot, "DC.WRT.5104.21.2026.6");
    assert_eq!(five_g.network_key, "dvb:5g-broadcast-eksperyment");
    assert_eq!(five_g.system, "5G Broadcast");
    assert!(five_g.is_experimental);
    let five_g_network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:5g-broadcast-eksperyment")
        .unwrap();
    assert_eq!(five_g_network.standard, "5G_BROADCAST");
    assert_eq!(five_g_network.scope, "experimental");
    assert!(five_g_network.is_experimental);
    assert_eq!(
        snapshot
            .transmitters
            .iter()
            .filter(|row| row.network_key == "dvb:5g-broadcast-eksperyment")
            .count(),
        3,
        "the 5G experiment has three transmitter rows"
    );

    let dvb_t2_experiment = find_decision(&snapshot, "DC.WRT.5104.24.2026.6");
    assert_eq!(dvb_t2_experiment.network_key, "dvb:dvb-t2-eksperyment");
    let experiment_network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dvb:dvb-t2-eksperyment")
        .unwrap();
    assert_eq!(experiment_network.scope, "experimental");
    assert!(experiment_network.is_experimental);

    // Official DVB identifiers are never inferred from UKE labels.
    for multiplex in &snapshot.multiplexes {
        assert_eq!(multiplex.official_ensemble_id, None);
        assert_eq!(multiplex.official_network_id, None);
        assert_eq!(multiplex.official_transport_stream_id, None);
    }
}

#[test]
fn maps_known_and_unknown_dvb_network_labels_and_scopes() {
    for (label, key) in [
        ("MUX1", "dvb:mux1"),
        ("MUX2", "dvb:mux2"),
        ("MUX3", "dvb:mux3"),
        ("MUX4", "dvb:mux4"),
        ("MUX6", "dvb:mux6"),
        ("MUX8", "dvb:mux8"),
        ("MUXL1", "dvb:muxl1"),
        ("MUXL7", "dvb:muxl7"),
        ("MUX Litwa", "dvb:mux-litwa"),
        ("5G Broadcast - eksperyment", "dvb:5g-broadcast-eksperyment"),
        ("DVB-T2 eksperyment", "dvb:dvb-t2-eksperyment"),
    ] {
        assert_eq!(PROFILE.network_key(label), key, "{label}");
    }
    assert_eq!(PROFILE.network_key("MUX5"), "dvb:mux5");
    assert_eq!(PROFILE.scope_for_key("dvb:mux-litwa"), "cross_border");
    assert_eq!(
        PROFILE.scope_for_key("dvb:5g-broadcast-eksperyment"),
        "experimental"
    );
    assert_eq!(PROFILE.scope_for_key("dvb:muxl3"), "local");
    assert_eq!(PROFILE.scope_for_key("dvb:mux3"), "national");
}

#[test]
fn normalizes_voivodeship_variants_to_canonical_lower_case() {
    let report = parse_csv(EDGE_R).expect("edge _r parses");
    let row = report
        .rows
        .iter()
        .find(|row| row.external_id == "9200001")
        .expect("the MUX8 row");
    assert_eq!(row.voivodeship.as_deref(), Some("łódzkie"));
    assert_eq!(row.station_name, "Łódź Test");

    assert_eq!(
        normalize_voivodeship(" ŚLĄSKIE "),
        Some("śląskie".to_string())
    );
    assert_eq!(
        normalize_voivodeship("SLASKIE"),
        Some("śląskie".to_string())
    );
    assert_eq!(
        normalize_voivodeship("NIEZNANE"),
        Some("NIEZNANE".to_string()),
        "unknown values are preserved, never invented"
    );
    assert_eq!(normalize_voivodeship("   "), None);
}

#[test]
fn parses_erp_dbw_fallback_lowercase_system_and_empty_bandwidth() {
    let dbw_only = replace_text(EDGE_R, ";DVB-T/T2;40;10;ND;", ";DVB-T/T2;30;;ND;");
    let report = parse_csv(&dbw_only).unwrap();
    let row = report
        .rows
        .iter()
        .find(|row| row.external_id == "9200001")
        .unwrap();
    assert_eq!(row.erp_dbw, Some(30.0));
    assert_eq!(row.erp_watts, Some(1_000.0));

    let lowercase = replace_text(EDGE_R, ";DVB-T/T2;", "; dvb-t/t2 ;");
    let report = parse_csv(&lowercase).unwrap();
    let row = report
        .rows
        .iter()
        .find(|row| row.external_id == "9200001")
        .unwrap();
    assert_eq!(row.system, "DVB-T/T2");

    let empty_bandwidth = replace_text(EDGE_R, ";191,5;7;", ";191,5;;");
    let report = parse_csv(&empty_bandwidth).unwrap();
    let row = report
        .rows
        .iter()
        .find(|row| row.external_id == "9200001")
        .unwrap();
    assert_eq!(row.bandwidth_hz, 8_000_000);
    assert_eq!(row.frequency_hz, 191_500_000);
}

#[test]
fn merges_regular_experimental_revoked_partial_and_invalid_rows() {
    let snapshot = merge_reports(
        &[parse_csv(EDGE_R).unwrap(), parse_csv(EDGE_H).unwrap()],
        as_of(),
    )
    .unwrap();
    assert_eq!(snapshot.source_rows, 14);
    assert_eq!(snapshot.skipped_invalid, 2);
    assert_eq!(snapshot.networks.len(), 9);
    assert_eq!(snapshot.multiplexes.len(), 9);
    assert_eq!(snapshot.sites.len(), 9);
    assert_eq!(snapshot.transmitters.len(), 11);
    assert!(snapshot.transmitters.iter().all(|row| row.is_current));

    // Two antenna rows for the same MUX8 decision survive as distinct
    // transmitters, and both carry the 7 MHz VHF bandwidth.
    let mux8_rows: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.site_external_id == "9200001")
        .collect();
    assert_eq!(mux8_rows.len(), 2);
    let mut configurations: Vec<&str> = mux8_rows
        .iter()
        .map(|row| row.antenna_configuration.as_deref().unwrap())
        .collect();
    configurations.sort_unstable();
    assert_eq!(configurations, ["1x2", "2x1"]);
    assert_ne!(mux8_rows[0].row_hash, mux8_rows[1].row_hash);
    assert!(mux8_rows.iter().all(|row| row.bandwidth_hz == 7_000_000
        && row.frequency_hz == 191_500_000
        && row.system == "DVB-T/T2"));
    assert_eq!(
        mux8_rows[0].erp_watts,
        Some(
            if mux8_rows[0].antenna_configuration.as_deref() == Some("1x2") {
                10_000.0
            } else {
                5_000.0
            }
        ),
        "decimal comma ERP must be parsed exactly"
    );

    // The regular decision that `_r` omits survives because `_h` is the
    // authoritative timeline; the experimental target at the same site/mux is
    // kept as a separate group.
    let regular = find_decision(&snapshot, "EDGE.REG.2022");
    assert!(regular.is_current);
    assert!(!regular.is_experimental);
    let experimental = find_decision(&snapshot, "EDGE.EXP.2026");
    assert!(experimental.is_current);
    assert!(experimental.is_experimental);
    assert_eq!(regular.site_external_id, experimental.site_external_id);
    assert_eq!(regular.mux_key, experimental.mux_key);
    assert_eq!(
        snapshot
            .transmitters
            .iter()
            .filter(|row| row.site_external_id == "9200012")
            .count(),
        2
    );

    // A full revocation removes its target and never becomes a transmitter.
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.REVOKED.TARGET.2024")
    );
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.site_external_id != "9200010")
    );

    // A partial revocation does not remove the target decision.
    let partial = find_decision(&snapshot, "EDGE.PARTIAL.2022");
    assert!(partial.is_current);
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.PARTIAL.REVOKE.2026")
    );

    // Invalid DMS and coordinates outside Poland are skipped, never stored.
    assert_eq!(snapshot.skipped_invalid, 2);
    for site in ["9200008", "9200009"] {
        assert!(
            snapshot
                .transmitters
                .iter()
                .all(|row| row.site_external_id != site)
        );
        assert!(
            snapshot
                .sites
                .iter()
                .all(|site_row| site_row.external_id != site)
        );
    }

    // Scope and standard classification for the edge networks.
    for (key, scope, standard, experimental) in [
        ("dvb:mux8", "national", "DVB-T/T2", false),
        ("dvb:mux3", "national", "DVB-T2", false),
        ("dvb:muxl1", "local", "DVB-T2", false),
        ("dvb:muxl4", "local", "DVB-T", false),
        ("dvb:mux-litwa", "cross_border", "DVB-T", false),
        (
            "dvb:5g-broadcast-eksperyment",
            "experimental",
            "5G_BROADCAST",
            true,
        ),
        ("dvb:dvb-t2-eksperyment", "experimental", "DVB-T2", true),
        ("dvb:muxl2", "local", "DVB-T2", false),
    ] {
        let network = snapshot
            .networks
            .iter()
            .find(|network| network.key == key)
            .unwrap_or_else(|| panic!("network {key} is missing"));
        assert_eq!(network.scope, scope, "{key}");
        assert_eq!(network.standard, standard, "{key}");
        assert_eq!(network.is_experimental, experimental, "{key}");
    }
}

#[test]
fn parses_sparse_revocations_and_reports_edge_row_counts() {
    let regular = parse_csv(EDGE_R).expect("the DVB edge CSV parses");
    assert_eq!(regular.rows_read, 11);
    assert_eq!(regular.rows.len(), 9, "two rows have invalid coordinates");
    assert_eq!(regular.skipped_invalid, 2);

    let history = parse_csv(EDGE_H).expect("sparse revocations parse");
    assert_eq!(history.rows_read, 6);
    let sparse = history
        .rows
        .iter()
        .find(|row| row.decision_number == "EDGE.REVOKE.2026")
        .expect("sparse revocation row");
    assert!(sparse.is_revocation());
    assert_eq!(sparse.external_id, "9200010");
    assert_eq!(sparse.mux_label, "MUX3");
    assert_eq!(sparse.block, "29");
    assert_eq!(sparse.station_name, "");
    assert_eq!(sparse.frequency_hz, 0);
    assert_eq!(sparse.latitude, None);
    assert_eq!(sparse.radiation_pattern, None);

    let partial = history
        .rows
        .iter()
        .find(|row| row.decision_number == "EDGE.PARTIAL.REVOKE.2026")
        .expect("partial revocation row");
    assert!(partial.is_revocation());
    assert!(partial.is_partial_revocation());
}

#[test]
fn rejects_a_zip_without_dvb_files() {
    let zip = zip_with(&[("pozwolenia_dab_r_2026-11-26.csv", EDGE_R)]);
    let error = parse_zip(&zip, as_of()).expect_err("DVB files are required");
    let message = error.to_string();
    assert!(
        message.contains("pozwolenia_ntc_r") && message.contains("pozwolenia_ntc_h"),
        "{message}"
    );
}

#[test]
fn rejects_a_missing_required_header() {
    let text = encoding_rs::WINDOWS_1250.decode(EDGE_H).0.into_owned();
    let broken = text.replacen("identyfikator", "station_id", 1);
    let (bytes, _, _) = encoding_rs::WINDOWS_1250.encode(&broken);
    let error = parse_csv(&bytes).expect_err("a renamed identifier column is schema drift");
    assert!(error.to_string().contains("identyfikator"), "{error}");
}

#[test]
fn selects_the_newest_matching_zip_resource_not_the_first_or_newest_any() {
    let body = r#"{
        "data": [
            {"id": "1", "type": "resource", "attributes": {
                "created": "2024-01-01T00:00:00Z",
                "title": "Wykazy pozwoleń radiowych dla stacji telewizyjnych",
                "format": "zip",
                "file_url": "https://example.test/old.zip"
            }},
            {"id": "2", "type": "resource", "attributes": {
                "created": "2026-11-30T08:25:19Z",
                "title": "Wykazy pozwoleń radiowych dla stacji telewizyjnych",
                "format": "zip",
                "file_url": "https://example.test/new.zip"
            }},
            {"id": "3", "type": "resource", "attributes": {
                "created": "2026-12-31T00:00:00Z",
                "title": "Wykazy pozwoleń radiowych dla stacji telewizyjnych",
                "format": "csv",
                "file_url": "https://example.test/new.csv"
            }},
            {"id": "4", "type": "resource", "attributes": {
                "created": "2027-01-01T00:00:00Z",
                "title": "Unrelated dataset",
                "format": "zip",
                "file_url": "https://example.test/unrelated.zip"
            }}
        ]
    }"#
    .as_bytes();

    let resource = select_latest_resource(body).unwrap();
    assert_eq!(resource.id, "2");
    assert_eq!(resource.file_url, "https://example.test/new.zip");
    assert_eq!(resource.created, "2026-11-30T08:25:19Z");
}

#[test]
fn rejects_an_empty_resource_list() {
    let error = select_latest_resource(br#"{"data": []}"#).unwrap_err();
    assert!(error.to_string().contains("resource"), "{error}");
}
