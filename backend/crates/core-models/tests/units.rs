use core_models::units::{dbm_to_watts, dbw_to_watts, watts_to_dbm, watts_to_dbw};

#[test]
fn power_conversions_match_known_values() {
    assert!((dbw_to_watts(0.0) - 1.0).abs() < 1e-12);
    assert!((dbw_to_watts(10.0) - 10.0).abs() < 1e-9);
    assert!((watts_to_dbw(10.0) - 10.0).abs() < 1e-9);
    assert!((dbm_to_watts(30.0) - 1.0).abs() < 1e-9);
    assert!((watts_to_dbm(1.0) - 30.0).abs() < 1e-9);
}
