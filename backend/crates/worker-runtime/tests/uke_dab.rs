//! Parser and merge fixtures for the UKE DAB+ permit source (Phase C11a).
//!
//! The full fixture is the 2026-11-26 DAB snapshot from dane.gov.pl dataset
//! 723. The edge fixture is derived from the same header and deliberately adds
//! an invalid coordinate pair, a revocation row, two active regular decisions,
//! a regular permit that only exists in `_h`, experimental rows, an expired
//! permit and a pending future permit.

use chrono::NaiveDate;
use worker_runtime::sources::uke_dab::{
    MergedSnapshot, TransmitterDraft, merge_reports, normalize_voivodeship, parse_csv, parse_zip,
    select_latest_resource,
};

const FULL_ZIP: &[u8] = include_bytes!("fixtures/phase_c11/dab.zip");
const EDGE_R: &[u8] = include_bytes!("fixtures/phase_c11/dab_edge_r.csv");
const EDGE_H: &[u8] = include_bytes!("fixtures/phase_c11/dab_edge_h.csv");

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

#[test]
fn parses_cp1250_dms_and_the_full_snapshot_counts() {
    let snapshot = parse_zip(FULL_ZIP, as_of()).expect("the researched DAB ZIP must parse");

    // `_r` and `_h` overlap; Lp. is a row number, not part of the identity.
    assert_eq!(snapshot.source_rows, 150);
    assert_eq!(snapshot.networks.len(), 17);
    assert_eq!(snapshot.multiplexes.len(), 25);
    assert_eq!(snapshot.sites.len(), 99);
    assert_eq!(snapshot.transmitters.len(), 105);
    assert_eq!(
        snapshot
            .transmitters
            .iter()
            .filter(|row| row.is_current)
            .count(),
        102,
        "three experimental permits expired before the snapshot date"
    );

    let row = find_decision(&snapshot, "DC.WRT.5101.664.2023.3");
    assert_eq!(row.site_external_id, "2958001");
    assert_eq!(row.mux_key, "dab:muxr3:6a");
    assert_eq!(row.frequency_hz, 181_936_000);
    assert_eq!(row.bandwidth_hz, 1_536_000);
    assert_eq!(row.erp_watts, Some(8_400.0));
    assert_eq!(row.erp_dbw, Some(39.24));
    assert_eq!(row.polarization.as_deref(), Some("V"));
    assert_eq!(row.antenna_configuration.as_deref(), Some("1x4"));
    assert_eq!(row.antenna_height_agl_m, Some(88.0));
    assert_eq!(row.site_height_amsl_m, Some(150.0));
    assert_eq!(row.valid_to, Some(date(2027, 2, 27)));
    assert_eq!(row.radiation_pattern.as_ref().map(Vec::len), Some(36));

    let site = snapshot
        .sites
        .iter()
        .find(|site| site.external_id == "2958001")
        .expect("Ciechanów site");
    assert_eq!(site.name, "Ciechanów ul. Monte Cassino");
    assert_eq!(site.voivodeship.as_deref(), Some("mazowieckie"));
    assert!((site.latitude - 52.871_944).abs() < 1e-6);
    assert!((site.longitude - 20.58).abs() < 1e-6);

    let network = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dab:muxr3")
        .expect("MUXR3 network");
    assert_eq!(network.label, "MUXR3");
    assert_eq!(network.scope, "national");
    assert!(!network.is_experimental);

    // Official DAB identifiers are never inferred from UKE labels.
    for multiplex in &snapshot.multiplexes {
        assert_eq!(multiplex.official_ensemble_id, None);
        assert_eq!(multiplex.official_network_id, None);
        assert_eq!(multiplex.official_transport_stream_id, None);
    }
}

#[test]
fn normalizes_voivodeship_variants_to_canonical_lower_case() {
    let report = parse_csv(EDGE_R).expect("edge _r parses");
    let site_one: Vec<_> = report
        .rows
        .iter()
        .filter(|row| row.external_id == "9100001")
        .collect();
    assert!(site_one.len() >= 2);
    assert!(
        site_one
            .iter()
            .all(|row| row.voivodeship.as_deref() == Some("śląskie")),
        "both ŚLĄSKIE and SLASKIE must normalize to śląskie"
    );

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

    for source in [
        "DOLNOŚLĄSKIE",
        "KUJAWSKO-POMORSKIE",
        "LUBELSKIE",
        "LUBUSKIE",
        "ŁÓDZKIE",
        "MAŁOPOLSKIE",
        "MAZOWIECKIE",
        "OPOLSKIE",
        "PODKARPACKIE",
        "PODLASKIE",
        "POMORSKIE",
        "ŚLĄSKIE",
        "ŚWIĘTOKRZYSKIE",
        "WARMIŃSKO-MAZURSKIE",
        "WIELKOPOLSKIE",
        "ZACHODNIOPOMORSKIE",
    ] {
        let normalized = normalize_voivodeship(source).unwrap();
        assert_eq!(normalized, source.to_lowercase(), "{source}");
    }
}

#[test]
fn muxrl_warszawa_keeps_the_regular_decision_that_r_omits() {
    let snapshot = parse_zip(FULL_ZIP, as_of()).unwrap();

    let regular = find_decision(&snapshot, "DC.WRT.5101.254.2024.2");
    assert_eq!(regular.site_external_id, "2315096");
    assert_eq!(regular.mux_key, "dab:muxrl-warszawa:10b");
    assert!(regular.is_current);
    assert!(!regular.is_experimental);

    let experimental = find_decision(&snapshot, "DC.WRT.5104.39.2026.5");
    assert_eq!(experimental.site_external_id, "2315096");
    assert_eq!(experimental.mux_key, "dab:muxrl-warszawa:10b");
    assert!(experimental.is_current);
    assert!(experimental.is_experimental);

    assert_ne!(regular.row_hash, experimental.row_hash);
}

#[test]
fn keeps_distinct_antenna_rows_for_one_decision() {
    let snapshot = parse_zip(FULL_ZIP, as_of()).unwrap();
    let rows: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.decision_number == "DC.WRT.5101.223.2025.3")
        .collect();

    assert_eq!(
        rows.len(),
        2,
        "the two antenna configurations are separate rows"
    );
    let mut configurations: Vec<&str> = rows
        .iter()
        .map(|row| row.antenna_configuration.as_deref().unwrap())
        .collect();
    configurations.sort_unstable();
    assert_eq!(configurations, ["1x1", "2x1"]);
    assert_ne!(rows[0].row_hash, rows[1].row_hash);
    assert!(rows.iter().all(|row| row.is_current));
}

#[test]
fn expired_experimental_permits_are_kept_but_not_current() {
    let snapshot = parse_zip(FULL_ZIP, as_of()).unwrap();

    let expired: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| !row.is_current)
        .collect();
    assert_eq!(expired.len(), 3);
    assert!(expired.iter().all(|row| row.is_experimental));
    assert!(
        expired.iter().any(
            |row| row.site_external_id == "2870562" && row.valid_to == Some(date(2026, 11, 28))
        )
    );
}

#[test]
fn merges_regular_experimental_expired_pending_and_revoked_rows() {
    let snapshot = merge_reports(
        &[parse_csv(EDGE_R).unwrap(), parse_csv(EDGE_H).unwrap()],
        as_of(),
    )
    .unwrap();
    assert_eq!(snapshot.source_rows, 16);
    assert_eq!(snapshot.networks.len(), 5);
    assert_eq!(snapshot.multiplexes.len(), 6);
    assert_eq!(snapshot.sites.len(), 7);
    assert_eq!(snapshot.transmitters.len(), 9);
    assert_eq!(
        snapshot
            .transmitters
            .iter()
            .filter(|row| row.is_current)
            .count(),
        7
    );

    // Two active regular decisions: the latest one wins, and both of its
    // antenna rows survive. The superseded 2023 decision is not current.
    let site_one: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.site_external_id == "9100001")
        .collect();
    assert_eq!(site_one.len(), 2);
    assert!(
        site_one
            .iter()
            .all(|row| row.decision_number == "EDGE.D2.2025")
    );
    assert!(site_one.iter().all(|row| row.is_current));
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.D1.2023")
    );
    let site_one_draft = snapshot
        .sites
        .iter()
        .find(|site| site.external_id == "9100001")
        .unwrap();
    assert_eq!(site_one_draft.voivodeship.as_deref(), Some("śląskie"));

    // Regular + experimental at the same local mux are both kept.
    let site_two: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.site_external_id == "9100002")
        .collect();
    assert_eq!(site_two.len(), 2);
    assert!(
        site_two
            .iter()
            .any(|row| row.decision_number == "EDGE.REG.2022"
                && !row.is_experimental
                && row.is_current)
    );
    assert!(
        site_two
            .iter()
            .any(|row| row.decision_number == "EDGE.EXP.2026"
                && row.is_experimental
                && row.is_current)
    );

    // Expired and pending permits are retained but not current.
    let expired = find_decision(&snapshot, "EDGE.EXPIRED.2025");
    assert!(!expired.is_current);
    assert_eq!(expired.valid_to, Some(date(2025, 6, 1)));
    let pending = find_decision(&snapshot, "EDGE.PENDING.2030");
    assert!(!pending.is_current);
    assert_eq!(pending.valid_from, Some(date(2030, 1, 1)));

    // A revocation never creates a transmitter and removes its target.
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.site_external_id != "9100005")
    );
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.REVOKE.2026")
    );

    // A revocation whose own status is non-experimental can target an
    // experimental decision at the same MUXRL Warszawa layer. The exact
    // decision number wins over the revocation row's class.
    let waw_regular = find_decision(&snapshot, "EDGE.WAW.REG.2022");
    assert!(waw_regular.is_current);
    assert!(!waw_regular.is_experimental);
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.WAW.EXP.2026"),
        "the exact experimental target must be revoked"
    );
    let waw_rows: Vec<&TransmitterDraft> = snapshot
        .transmitters
        .iter()
        .filter(|row| row.site_external_id == "9100008")
        .collect();
    assert_eq!(waw_rows.len(), 1);
    assert_eq!(waw_rows[0].decision_number, "EDGE.WAW.REG.2022");
    assert!(waw_rows[0].is_current);

    // `Uchylenie w części` is not a full revocation. The target decision stays
    // current and the partial event never becomes a transmitter.
    let partial_target = find_decision(&snapshot, "EDGE.PARTIAL.2022");
    assert!(partial_target.is_current);
    assert!(
        snapshot
            .transmitters
            .iter()
            .all(|row| row.decision_number != "EDGE.PARTIAL.REVOKE.2026")
    );

    // Invalid DMS pairs, including coordinates outside Poland, are skipped.
    assert_eq!(snapshot.skipped_invalid, 2);
    for site in ["9100006", "9100010"] {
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

    let nd = find_decision(&snapshot, "EDGE.ND.2024");
    assert!(nd.is_current);
    assert_eq!(nd.radiation_pattern, None);

    let directional = find_decision(&snapshot, "EDGE.D2.2025");
    assert_eq!(
        directional.radiation_pattern.as_ref().map(Vec::len),
        Some(36)
    );

    let muxr3 = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dab:muxr3")
        .unwrap();
    assert_eq!(muxr3.scope, "national");
    let local = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dab:muxrl-test")
        .unwrap();
    assert_eq!(local.scope, "local");
    let experimental = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dab:muxr-explodz")
        .unwrap();
    assert_eq!(experimental.scope, "experimental");
    assert!(experimental.is_experimental);
    let warszawa = snapshot
        .networks
        .iter()
        .find(|network| network.key == "dab:muxrl-warszawa")
        .unwrap();
    assert_eq!(warszawa.scope, "local");
    assert!(!warszawa.is_experimental);
}

#[test]
fn ignores_a_leading_pole_legend_line_and_parses_sparse_revocations() {
    let regular = parse_csv(EDGE_R).expect("the legend prefix is tolerated");
    assert_eq!(regular.rows_read, 10);
    assert_eq!(regular.rows.len(), 8, "two rows have invalid coordinates");
    assert_eq!(regular.skipped_invalid, 2);

    let history = parse_csv(EDGE_H).expect("sparse revocations parse");
    let sparse = history
        .rows
        .iter()
        .find(|row| row.decision_number == "EDGE.REVOKE.2026")
        .expect("sparse revocation row");
    assert!(sparse.is_revocation());
    assert_eq!(sparse.external_id, "9100005");
    assert_eq!(sparse.mux_label, "MUXR3");
    assert_eq!(sparse.block, "11A");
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
fn rejects_a_zip_without_dab_files() {
    let zip = zip_with(&[("pozwolenia_ukf_r_2026-11-26.csv", EDGE_R)]);
    let error = parse_zip(&zip, as_of()).expect_err("DAB files are required");
    let message = error.to_string();
    assert!(
        message.contains("pozwolenia_dab_r") && message.contains("pozwolenia_dab_h"),
        "{message}"
    );
}

#[test]
fn rejects_a_snapshot_with_too_many_invalid_coordinates() {
    let zip = zip_with(&[
        ("pozwolenia_dab_r_2026-11-26.csv", EDGE_R),
        ("pozwolenia_dab_h_2026-11-26.csv", EDGE_H),
    ]);
    let error = parse_zip(&zip, as_of()).expect_err("invalid coordinates must fail the snapshot");
    assert!(error.to_string().contains("coordinate"), "{error}");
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
                "title": "Wykazy pozwoleń radiowych dla stacji radiofonicznych",
                "format": "zip",
                "file_url": "https://example.test/old.zip"
            }},
            {"id": "2", "type": "resource", "attributes": {
                "created": "2026-11-30T08:25:19Z",
                "title": "Wykazy pozwoleń radiowych dla stacji radiofonicznych",
                "format": "zip",
                "file_url": "https://example.test/new.zip"
            }},
            {"id": "3", "type": "resource", "attributes": {
                "created": "2026-12-31T00:00:00Z",
                "title": "Wykazy pozwoleń radiowych dla stacji radiofonicznych",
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
