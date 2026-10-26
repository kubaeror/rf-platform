use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};

#[test]
fn computes_warsaw_krakow_distance_and_bearing() {
    let warsaw = Coordinate::new(52.2297, 21.0122).unwrap();
    let krakow = Coordinate::new(50.0647, 19.9450).unwrap();
    let km = haversine_km(warsaw, krakow);
    assert!((km - 252.0).abs() < 3.0, "km={km}");
    let bearing = initial_bearing_deg(warsaw, krakow);
    assert!((190.0..230.0).contains(&bearing), "bearing={bearing}");
}

#[test]
fn same_point_is_zero_distance_and_bearing_is_finite() {
    let a = Coordinate::new(52.0, 21.0).unwrap();
    assert_eq!(haversine_km(a, a), 0.0);
    assert!(initial_bearing_deg(a, a).is_finite());
}
