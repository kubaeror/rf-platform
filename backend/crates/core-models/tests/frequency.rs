use core_models::frequency::{FrequencyUnit, parse_frequency_hz, parse_frequency_list_hz};

#[test]
fn parses_mhz_with_comma_and_dot() {
    assert_eq!(
        parse_frequency_hz("145,500", FrequencyUnit::MHz).unwrap(),
        145_500_000
    );
    assert_eq!(
        parse_frequency_hz("145.500 MHz", FrequencyUnit::Hz).unwrap(),
        145_500_000
    );
}

#[test]
fn parses_ghz_and_khz() {
    assert_eq!(
        parse_frequency_hz("7,100", FrequencyUnit::GHz).unwrap(),
        7_100_000_000
    );
    assert_eq!(
        parse_frequency_hz("12.5 kHz", FrequencyUnit::Hz).unwrap(),
        12_500
    );
}

#[test]
fn rounds_sub_hz_precision_to_nearest_hz() {
    assert_eq!(
        parse_frequency_hz("145.123456789 MHz", FrequencyUnit::MHz).unwrap(),
        145_123_457
    );
    assert_eq!(
        parse_frequency_hz("0.000000001 GHz", FrequencyUnit::GHz).unwrap(),
        1
    );
}

#[test]
fn rejects_zero_negative_and_garbage() {
    assert!(parse_frequency_hz("0", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("-1", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("abc", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_hz("145.1.2", FrequencyUnit::MHz).is_err());
}

#[test]
fn parses_rrl_comma_separated_list_with_space() {
    let values = parse_frequency_list_hz("145,500, 145,600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_dot_decimal_bare_comma_list() {
    let values = parse_frequency_list_hz("145.500,145.600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_mixed_decimal_styles_with_comma_space() {
    let values = parse_frequency_list_hz("145,500, 145.600", FrequencyUnit::MHz).unwrap();
    assert_eq!(values, vec![145_500_000, 145_600_000]);
}

#[test]
fn parses_semicolon_and_newline_lists() {
    assert_eq!(
        parse_frequency_list_hz("7,100; 7,200\n7,300", FrequencyUnit::GHz).unwrap(),
        vec![7_100_000_000, 7_200_000_000, 7_300_000_000]
    );
}

#[test]
fn rejects_bare_comma_ambiguity() {
    assert!(parse_frequency_list_hz("145,500,145,600", FrequencyUnit::MHz).is_err());
}

#[test]
fn rejects_mixed_decimal_ambiguity() {
    assert!(parse_frequency_list_hz("145,500,145.600", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("145.500,145,600", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("1,234.5", FrequencyUnit::MHz).is_err());
    assert!(parse_frequency_list_hz("145,500 145.600", FrequencyUnit::MHz).is_err());
}

#[test]
fn empty_list_is_empty() {
    assert_eq!(
        parse_frequency_list_hz("  ", FrequencyUnit::MHz).unwrap(),
        Vec::<i64>::new()
    );
}
