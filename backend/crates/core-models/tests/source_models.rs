use chrono::NaiveDate;
use core_models::enums::{NetworkType, SiteCategory, SourceType, StationStatus};
use core_models::models::{NetworkSiteDraft, SourceDraft};
use serde_json::json;

#[test]
fn source_defaults_and_validation() {
    let mut source = SourceDraft::new(SourceType::Rrl, json!({"a": 1}));
    assert_eq!(source.occurrence_count, 1);
    assert!(source.validate().is_ok());
    source.occurrence_count = 0;
    assert!(source.validate().is_err());
}

#[test]
fn network_site_defaults_and_validation() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    assert_eq!(site.status, StationStatus::Active);
    assert_eq!(site.site_category, SiteCategory::Bts);
    assert!(site.validate().is_ok());

    site.band_min_hz = Some(2_100_000_000);
    site.band_max_hz = Some(1_800_000_000);
    assert!(site.validate().is_err());

    site.band_min_hz = Some(1_800_000_000);
    site.band_max_hz = Some(2_100_000_000);
    assert!(site.validate().is_ok());
}

#[test]
fn network_site_rejects_invalid_validity_window() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.valid_from = Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
    site.valid_to = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert!(site.validate().is_err());
}
