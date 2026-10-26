use chrono::NaiveDate;
use core_models::dates::{data_cutoff, is_on_or_after_cutoff, parse_date, parse_optional_date};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn parses_excel_serials() {
    assert_eq!(parse_date("46023").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("45658").unwrap(), d(2025, 1, 1));
    assert_eq!(parse_date("46023.75").unwrap(), d(2026, 1, 1));
}

#[test]
fn parses_polish_and_iso_dates() {
    assert_eq!(parse_date("01.01.2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("1.1.2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026-01-01").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026/01/01").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("01/01/2026").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("2026-01-01T12:30:00Z").unwrap(), d(2026, 1, 1));
    assert_eq!(parse_date("01.01.2026 12:30").unwrap(), d(2026, 1, 1));
}

#[test]
fn rejects_day_first_years_that_are_not_exactly_four_digits() {
    assert!(parse_date("01.01.26").is_err());
    assert!(parse_date("01.01.202").is_err());
    assert!(parse_date("01/01/26").is_err());
    assert!(parse_date("01/01/202").is_err());
}

#[test]
fn rejects_numeric_dates_above_the_excel_serial_cap() {
    assert!(parse_date("20260101").is_err());
    assert!(parse_date("202601").is_err());
    assert!(parse_date("2958466").is_err());
    assert!(parse_date("73416").is_err());
}

#[test]
fn parses_excel_serial_boundaries() {
    assert_eq!(parse_date("00001").unwrap(), d(1900, 1, 1));
    assert_eq!(parse_date("00059").unwrap(), d(1900, 2, 28));
    assert!(parse_date("00060").is_err());
    assert_eq!(parse_date("00061").unwrap(), d(1900, 3, 1));
    assert!(parse_date("00000").is_err());
    assert_eq!(parse_date("73415").unwrap(), d(2100, 12, 31));
}

#[test]
fn rejects_invalid_dates_and_fake_excel_leap_day() {
    assert!(parse_date("31.02.2026").is_err());
    assert!(parse_date("60").is_err());
    assert!(parse_date("2026").is_err());
    assert!(parse_date("").is_err());
    assert!(parse_date("2026-13-01").is_err());
}

#[test]
fn cutoff_is_2026_01_01() {
    assert_eq!(data_cutoff(), d(2026, 1, 1));
    assert!(!is_on_or_after_cutoff(d(2025, 12, 31)));
    assert!(is_on_or_after_cutoff(d(2026, 1, 1)));
}

#[test]
fn optional_date_treats_blank_and_dash_as_none() {
    assert_eq!(parse_optional_date("").unwrap(), None);
    assert_eq!(parse_optional_date(" - ").unwrap(), None);
    assert_eq!(
        parse_optional_date("01.01.2026").unwrap(),
        Some(d(2026, 1, 1))
    );
}
