use rf_engine::propagation::{
    Audibility, Receiver, classify_audibility, earth_curvature_drop_m, erp_dbw_to_eirp_dbm,
    fresnel_radius_m, fspl_db, geometric_los, received_power_dbm,
};

#[test]
fn fspl_and_received_power_match_known_values() {
    let fspl = fspl_db(10.0, 100_000_000);
    assert!((fspl - 92.44).abs() < 0.01, "fspl={fspl}");
    let receiver = Receiver::default();
    let power = received_power_dbm(30.0, 10.0, 100_000_000, &receiver);
    assert!((power - -62.44).abs() < 0.01, "power={power}");
}

#[test]
fn erp_dbw_to_eirp_dbm_uses_dipole_offset() {
    assert!((erp_dbw_to_eirp_dbm(20.0) - 52.15).abs() < 0.01);
}

#[test]
fn audibility_thresholds_are_inclusive_and_six_db_marginal() {
    assert_eq!(classify_audibility(-100.0, -100.0), Audibility::Audible);
    assert_eq!(classify_audibility(-105.9, -100.0), Audibility::Marginal);
    assert_eq!(classify_audibility(-106.1, -100.0), Audibility::OutOfRange);
}

#[test]
fn earth_curvature_and_fresnel_match_known_values() {
    assert!((earth_curvature_drop_m(10.0) - 1.962).abs() < 0.01);
    assert!((fresnel_radius_m(5.0, 5.0, 100_000_000) - 86.60).abs() < 0.1);
}

#[test]
fn geometric_los_reports_clear_and_blocked_paths() {
    let blocked = geometric_los(10.0, 100_000_000, 30.0, 2.0);
    assert!(!blocked.clear);
    let clear = geometric_los(10.0, 100_000_000, 100.0, 100.0);
    assert!(clear.clear);
}
