use core_models::enums::{RegistryType, SourceType, StationStatus};
use core_models::keys::{registry_entry_business_key, registry_entry_row_hash};
use core_models::models::RegistryEntryDraft;

fn ship() -> RegistryEntryDraft {
    let mut r = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    r.permit_number = Some("SHIP-1".into());
    r.name = Some("PAS-74".into());
    r.callsign = Some("SPG4490".into());
    r.mmsi = Some("261032820".into());
    r.valid_to = Some(chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap());
    r
}

#[test]
fn registry_defaults_and_validation() {
    let r = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    assert_eq!(r.status, StationStatus::Active);
    assert!(r.validate().is_ok());

    let mut bad = r.clone();
    bad.frequency_min_hz = Some(200);
    bad.frequency_max_hz = Some(100);
    assert!(bad.validate().is_err());
}

#[test]
fn registry_keys_are_stable_and_identity_sensitive() {
    let a = ship();
    let mut b = a.clone();
    b.name = Some("  pas-74 ".into());
    b.callsign = Some("spg4490".into());
    assert_eq!(
        registry_entry_business_key(&a),
        registry_entry_business_key(&b)
    );
    assert_eq!(registry_entry_row_hash(&a), registry_entry_row_hash(&b));

    let mut c = a.clone();
    c.callsign = Some("SPG0000".into());
    assert_ne!(
        registry_entry_business_key(&a),
        registry_entry_business_key(&c)
    );
}

#[test]
fn registry_hashes_are_64_lowercase_hex() {
    let key = registry_entry_business_key(&ship());
    assert_eq!(key.len(), 64);
    assert!(
        key.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}
