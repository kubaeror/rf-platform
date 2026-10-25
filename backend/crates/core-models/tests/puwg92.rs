use core_models::coords::Coordinate;
use core_models::puwg92::{Puwg92Point, parse_puwg92_text, puwg92_to_wgs84, wgs84_to_puwg92};

#[test]
fn parses_nmt_style_text() {
    let p = parse_puwg92_text("x=486617&y=637928&h=110.7").unwrap();
    assert_eq!(
        p,
        Puwg92Point {
            x_northing: 486617.0,
            y_easting: 637928.0,
            height_m: Some(110.7)
        }
    );
    let no_height = parse_puwg92_text("x=486617; y=637928").unwrap();
    assert_eq!(no_height.height_m, None);
}

#[test]
fn converts_known_point_to_wgs84() {
    let c = puwg92_to_wgs84(Puwg92Point {
        x_northing: 486617.0,
        y_easting: 637928.0,
        height_m: None,
    })
    .unwrap();
    assert!((c.lat() - 52.22830333024).abs() < 1e-6);
    assert!((c.lon() - 21.020131525773).abs() < 1e-6);
}

#[test]
fn round_trips_wgs84_to_puwg92() {
    let c = Coordinate::new(52.22830333024, 21.020131525773).unwrap();
    let p = wgs84_to_puwg92(c).unwrap();
    assert!((p.x_northing - 486617.0).abs() < 0.01);
    assert!((p.y_easting - 637928.0).abs() < 0.01);
    assert_eq!(p.height_m, None);
}

#[test]
fn rejects_malformed_puwg92_text() {
    assert!(parse_puwg92_text("x=486617").is_err());
    assert!(parse_puwg92_text("x=abc&y=637928").is_err());
    assert!(parse_puwg92_text("x=NaN&y=637928").is_err());
    assert!(parse_puwg92_text("").is_err());
}

#[test]
fn rejects_non_finite_projection_output() {
    assert!(
        puwg92_to_wgs84(Puwg92Point {
            x_northing: f64::MAX,
            y_easting: f64::MAX,
            height_m: None,
        })
        .is_err()
    );
}
