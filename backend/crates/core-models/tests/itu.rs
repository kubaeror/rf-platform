use core_models::enums::Modulation;
use core_models::itu::{EmissionCode, parse_emission_code};

fn parse(s: &str) -> EmissionCode {
    parse_emission_code(s).unwrap()
}

#[test]
fn parses_standard_bandwidth_and_designator() {
    let code = parse("5K00A3EJN");
    assert_eq!(code.raw, "5K00A3EJN");
    assert_eq!(code.bandwidth_hz, Some(5_000));
    assert_eq!(code.modulation_class, Some('A'));
    assert_eq!(code.modulation, Modulation::Am);
    assert_eq!(code.nature.as_deref(), Some("3E"));
    assert_eq!(code.info.as_deref(), Some("JN"));
    assert_eq!(code.is_digital, Some(false));
}

#[test]
fn parses_all_real_airport_codes_without_panicking() {
    let codes = [
        "5K00A3EJN",
        "6K80A3EJN",
        "V1DBN",
        "V7DXX",
        "A8XXF",
        "A9WWF",
        "14K0G1D",
        "A3E",
        "A2D",
        "13K0A2D",
        "P0N",
        "12M0M1D",
        "J3E",
        "5K40J3E",
        "20M0A1DAN",
        "A9W",
        "20K0A9W",
        "6K00A3E",
        "32K3A7N",
        "A8N",
        "M7WAN",
    ];
    for raw in codes {
        let code = parse(raw);
        assert_eq!(code.raw, raw);
    }
}

#[test]
fn maps_itu_classes_to_platform_modulation() {
    assert_eq!(parse("A3E").modulation, Modulation::Am);
    assert_eq!(parse("F3E").modulation, Modulation::Fm);
    assert_eq!(parse("G1D").modulation, Modulation::Pm);
    assert_eq!(parse("J3E").modulation, Modulation::Ssb);
    assert_eq!(parse("P0N").modulation, Modulation::Pulse);
}

#[test]
fn non_standard_codes_degrade_to_unknown() {
    let v1 = parse("V1DBN");
    assert_eq!(v1.bandwidth_hz, None);
    assert_eq!(v1.modulation_class, Some('V'));
    assert_eq!(v1.modulation, Modulation::Unknown);
    assert_eq!(v1.nature.as_deref(), Some("1D"));
    assert_eq!(v1.info.as_deref(), Some("BN"));
    assert_eq!(v1.is_digital, None);

    let m7 = parse("M7WAN");
    assert_eq!(m7.bandwidth_hz, None);
    assert_eq!(m7.modulation, Modulation::Unknown);
    assert_eq!(m7.is_digital, None);
}

#[test]
fn parses_bandwidth_units_and_decimals() {
    assert_eq!(parse("14K0G1D").bandwidth_hz, Some(14_000));
    assert_eq!(parse("12M0M1D").bandwidth_hz, Some(12_000_000));
    assert_eq!(parse("20M0A1DAN").bandwidth_hz, Some(20_000_000));
    assert_eq!(parse("32K3A7N").bandwidth_hz, Some(32_300));
    assert_eq!(parse("6K80A3EJN").bandwidth_hz, Some(6_800));
}

#[test]
fn digital_inference_is_conservative() {
    assert_eq!(parse("A3E").is_digital, Some(false));
    assert_eq!(parse("A2D").is_digital, Some(true));
    assert_eq!(parse("G1D").is_digital, Some(true));
    assert_eq!(parse("A8XXF").is_digital, None);
    assert_eq!(parse("A8N").is_digital, None);
}

#[test]
fn normalizes_case_and_rejects_empty() {
    assert_eq!(parse(" 5k00a3ejn ").raw, "5K00A3EJN");
    assert!(parse_emission_code("   ").is_err());
}
