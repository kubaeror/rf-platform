use core_models::coords::{
    Coordinate, parse_coordinate_dms, parse_latitude_dms, parse_longitude_dms,
    parse_packed_coordinate, parse_packed_coordinate_lenient, parse_packed_dms_value,
    parse_packed_dms_value_lenient,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn parses_rrl_dms() {
    let c = parse_coordinate_dms("51N02'21\"", "21E03'40\"").unwrap();
    assert!(close(c.lat(), 51.0 + 2.0 / 60.0 + 21.0 / 3600.0));
    assert!(close(c.lon(), 21.0 + 3.0 / 60.0 + 40.0 / 3600.0));
}

#[test]
fn parses_radiolink_decimal_seconds_with_double_apostrophe() {
    let c = parse_coordinate_dms("54N20'45.3''", "18E43'49.2''").unwrap();
    assert!(close(c.lat(), 54.0 + 20.0 / 60.0 + 45.3 / 3600.0));
    assert!(close(c.lon(), 18.0 + 43.0 / 60.0 + 49.2 / 3600.0));
}

#[test]
fn parses_hemisphere_after_seconds_and_degree_symbol() {
    let c = parse_coordinate_dms("49°51'00\"N", "19°19'41\"E").unwrap();
    assert!(close(c.lat(), 49.0 + 51.0 / 60.0));
    assert!(close(c.lon(), 19.0 + 19.0 / 60.0 + 41.0 / 3600.0));
}

#[test]
fn parses_southern_and_western_hemispheres() {
    assert!(parse_latitude_dms("33S30'00\"").unwrap() < 0.0);
    assert!(parse_longitude_dms("70W15'00\"").unwrap() < 0.0);
}

#[test]
fn rejects_minutes_or_seconds_at_sixty() {
    assert!(parse_latitude_dms("51N60'00\"").is_err());
    assert!(parse_latitude_dms("51N02'60\"").is_err());
}

#[test]
fn rejects_wrong_hemisphere_for_axis() {
    assert!(parse_latitude_dms("51E02'21\"").is_err());
    assert!(parse_longitude_dms("21N03'40\"").is_err());
}

#[test]
fn rejects_out_of_range_latitude_and_longitude() {
    assert!(parse_latitude_dms("91N00'00\"").is_err());
    assert!(parse_longitude_dms("181E00'00\"").is_err());
    assert!(parse_latitude_dms("90N00'01\"").is_err());
}

#[test]
fn accepts_exact_latitude_and_longitude_boundaries() {
    assert_eq!(parse_latitude_dms("90N00'00\"").unwrap(), 90.0);
    assert_eq!(parse_longitude_dms("180E00'00\"").unwrap(), 180.0);

    let c = parse_packed_coordinate("900000", "1800000").unwrap();
    assert_eq!(c.lat(), 90.0);
    assert_eq!(c.lon(), 180.0);
}

#[test]
fn parses_airport_and_pwp_packed_dms() {
    let airport = parse_packed_coordinate("501920", "212744").unwrap();
    assert!(close(airport.lat(), 50.0 + 19.0 / 60.0 + 20.0 / 3600.0));
    assert!(close(airport.lon(), 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));

    let pwp = parse_packed_coordinate("500828", "192405").unwrap();
    assert!(close(pwp.lat(), 50.0 + 8.0 / 60.0 + 28.0 / 3600.0));
    assert!(close(pwp.lon(), 19.0 + 24.0 / 60.0 + 5.0 / 3600.0));
}

#[test]
fn parses_seven_digit_packed_values() {
    assert!(close(
        parse_packed_dms_value("0212744").unwrap(),
        21.0 + 27.0 / 60.0 + 44.0 / 3600.0
    ));
    let c = parse_packed_coordinate("0501920", "0212744").unwrap();
    assert!(close(c.lat(), 50.0 + 19.0 / 60.0 + 20.0 / 3600.0));
}

#[test]
fn rejects_invalid_packed_dms() {
    assert!(parse_packed_coordinate("501960", "212744").is_err());
    assert!(parse_packed_coordinate("50192", "212744").is_err());
    assert!(parse_packed_coordinate("911920", "212744").is_err());
    assert!(parse_packed_coordinate("501920", "212760").is_err());
}

#[test]
fn lenient_packed_dms_accepts_five_digit_values() {
    let (value, normalized) = parse_packed_dms_value_lenient("5240 1").expect("lenient value");
    assert!(normalized);
    assert!(close(value, 52.0 + 40.0 / 60.0 + 1.0 / 3600.0));

    let (coordinate, normalized) =
        parse_packed_coordinate_lenient("5240 1", "192405").expect("lenient coordinate");
    assert!(normalized);
    assert!(close(coordinate.lat(), 52.0 + 40.0 / 60.0 + 1.0 / 3600.0));
    assert!(close(coordinate.lon(), 19.0 + 24.0 / 60.0 + 5.0 / 3600.0));
}

#[test]
fn lenient_packed_dms_normalizes_second_carry() {
    let (value, normalized) = parse_packed_dms_value_lenient("515881").expect("lenient value");
    assert!(normalized);
    assert!(close(value, 51.0 + 59.0 / 60.0 + 21.0 / 3600.0));

    let (coordinate, normalized) =
        parse_packed_coordinate_lenient("515881", "212744").expect("lenient coordinate");
    assert!(normalized);
    assert!(close(coordinate.lat(), 51.0 + 59.0 / 60.0 + 21.0 / 3600.0));
    assert!(close(coordinate.lon(), 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));
}

#[test]
fn lenient_packed_dms_normalizes_minute_carry() {
    let (value, normalized) = parse_packed_dms_value_lenient("526001").expect("lenient value");
    assert!(normalized);
    assert!(close(value, 53.0 + 0.0 / 60.0 + 1.0 / 3600.0));
}

#[test]
fn lenient_packed_dms_still_rejects_out_of_range_axes() {
    assert!(parse_packed_coordinate_lenient("911920", "212744").is_err());
    assert!(parse_packed_coordinate_lenient("501920", "1810000").is_err());
}

#[test]
fn lenient_packed_dms_accepts_seven_digit_values() {
    let (value, normalized) =
        parse_packed_dms_value_lenient("0212744").expect("lenient 7-digit value");
    assert!(!normalized);
    assert!(close(value, 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));

    let (coordinate, normalized) =
        parse_packed_coordinate_lenient("0501920", "0212744").expect("lenient 7-digit coordinate");
    assert!(!normalized);
    assert!(close(coordinate.lat(), 50.0 + 19.0 / 60.0 + 20.0 / 3600.0));
    assert!(close(coordinate.lon(), 21.0 + 27.0 / 60.0 + 44.0 / 3600.0));

    let (value, normalized) =
        parse_packed_dms_value_lenient("0501981").expect("lenient 7-digit carry");
    assert!(normalized);
    assert!(close(value, 50.0 + 20.0 / 60.0 + 21.0 / 3600.0));
}

#[test]
fn lenient_packed_dms_rejects_non_digit_or_wrong_length_values() {
    assert!(parse_packed_dms_value_lenient("19240X").is_err());
    assert!(parse_packed_dms_value_lenient("1924").is_err());
    assert!(parse_packed_dms_value_lenient("19240550").is_err());
}

#[test]
fn strict_packed_parser_stays_strict() {
    assert!(parse_packed_dms_value("5240 1").is_err());
    assert!(parse_packed_dms_value("515881").is_err());
    assert!(parse_packed_coordinate("5240 1", "192405").is_err());
    assert!(parse_packed_coordinate("515881", "212744").is_err());
}

#[test]
fn coordinate_new_rejects_non_finite_and_out_of_range() {
    assert!(Coordinate::new(f64::NAN, 0.0).is_err());
    assert!(Coordinate::new(0.0, f64::INFINITY).is_err());
    assert!(Coordinate::new(91.0, 0.0).is_err());
    assert!(Coordinate::new(0.0, 181.0).is_err());
}

#[test]
fn coordinate_deserialization_rejects_invalid_values() {
    assert!(serde_json::from_str::<Coordinate>(r#"{"lat": 91.0, "lon": 0.0}"#).is_err());
    assert!(serde_json::from_str::<Coordinate>(r#"{"lat": 52.0, "lon": 181.0}"#).is_err());
    assert!(serde_json::from_str::<Coordinate>(r#"{"lat": 52.0, "lon": 21.0}"#).is_ok());
}
