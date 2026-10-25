use core_models::text::{
    normalize_callsign, normalize_channel_number, normalize_optional_callsign,
    normalize_optional_text, normalize_text,
};

#[test]
fn normalize_text_collapses_whitespace_and_case() {
    assert_eq!(normalize_text("  Radio   Łódź\u{00a0}FM "), "radio łódź fm");
}

#[test]
fn normalize_callsign_uppercases() {
    assert_eq!(normalize_callsign(" sp5abc "), "SP5ABC");
}

#[test]
fn normalize_channel_number_strips_trailing_apostrophes() {
    assert_eq!(normalize_channel_number(" 12' "), "12");
    assert_eq!(normalize_channel_number("7A ''"), "7A");
    assert_eq!(normalize_channel_number("  "), "");
}

#[test]
fn optional_normalizers_treat_blank_as_none() {
    assert_eq!(
        normalize_optional_text(Some("  A  B ")),
        Some("a b".to_string())
    );
    assert_eq!(normalize_optional_text(Some("   ")), None);
    assert_eq!(normalize_optional_text(None), None);
    assert_eq!(
        normalize_optional_callsign(Some(" sp5abc ")),
        Some("SP5ABC".to_string())
    );
    assert_eq!(normalize_optional_callsign(Some("  ")), None);
}
