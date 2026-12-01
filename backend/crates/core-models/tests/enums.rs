use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, NetworkType,
    Polarization, RegistryType, SiteCategory, SourceType, StationKind, StationStatus,
};

#[test]
fn enum_strings_match_database_values() {
    assert_eq!(SourceType::Rrl.as_str(), "RRL");
    assert_eq!(SourceType::BroadcastTv.as_str(), "BROADCAST_TV");
    assert_eq!(SourceType::Community.as_str(), "COMMUNITY");
    assert_eq!(StationKind::Fb.as_str(), "FB");
    assert_eq!(StationKind::Broadcast.as_str(), "BROADCAST");
    assert_eq!(Modulation::Ssb.as_str(), "SSB");
    assert_eq!(Modulation::Ofdm.as_str(), "OFDM");
    assert_eq!(LocationPrecision::PackedDms.as_str(), "PACKED_DMS");
    assert_eq!(DataQuality::High.as_str(), "HIGH");
    assert_eq!(ChannelRole::Broadcast.as_str(), "BROADCAST");
    assert_eq!(ModulationSource::Itu.as_str(), "ITU");
    assert_eq!(Polarization::RightCircular.as_str(), "R");
    assert_eq!(StationStatus::ConfirmedDead.as_str(), "CONFIRMED_DEAD");
    assert_eq!(NetworkType::Nr.as_str(), "NR");
    assert_eq!(NetworkType::GsmR.as_str(), "GSM-R");
    assert_eq!(NetworkType::Iot.as_str(), "IOT");
    assert_eq!(SiteCategory::Bts.as_str(), "BTS");
    assert_eq!(SiteCategory::Other.as_str(), "OTHER");
}

#[test]
fn site_category_round_trips_and_defaults_to_bts() {
    let values: Vec<&str> = SiteCategory::ALL.iter().map(|v| v.as_str()).collect();
    assert_eq!(values, vec!["BTS", "OTHER"]);
    assert_eq!(SiteCategory::default(), SiteCategory::Bts);

    for value in SiteCategory::ALL {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(json, format!("\"{}\"", value.as_str()));
        let back: SiteCategory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, *value);
        assert_eq!(value.as_str().parse::<SiteCategory>().unwrap(), *value);
    }

    assert_eq!(
        "other".parse::<SiteCategory>().unwrap(),
        SiteCategory::Other
    );
}

#[test]
fn network_type_iot_round_trips_through_serde_json() {
    let json = serde_json::to_string(&NetworkType::Iot).unwrap();
    assert_eq!(json, "\"IOT\"");
    let back: NetworkType = serde_json::from_str(&json).unwrap();
    assert_eq!(back, NetworkType::Iot);
    assert_eq!("IOT".parse::<NetworkType>().unwrap(), NetworkType::Iot);
}

#[test]
fn registry_type_matches_database_values_and_round_trips() {
    let values: Vec<&str> = RegistryType::ALL.iter().map(|v| v.as_str()).collect();
    assert_eq!(
        values,
        vec![
            "MARITIME_SHIP",
            "MARITIME_COAST",
            "AVIATION_AIRCRAFT",
            "RADIOLOCATION",
            "RADIONAVIGATION",
        ]
    );

    for value in RegistryType::ALL {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(json, format!("\"{}\"", value.as_str()));
        let back: RegistryType = serde_json::from_str(&json).unwrap();
        assert_eq!(back, *value);
        assert_eq!(value.as_str().parse::<RegistryType>().unwrap(), *value);
    }
}

#[test]
fn station_kind_covers_all_database_values_in_order() {
    let values: Vec<&str> = StationKind::ALL.iter().map(|v| v.as_str()).collect();
    assert_eq!(
        values,
        vec![
            "FB",
            "FS",
            "ML",
            "MO",
            "FC",
            "MS",
            "FW",
            "LINK",
            "SITE",
            "AIRPORT",
            "REPEATER",
            "BROADCAST"
        ]
    );
}

#[test]
fn enums_round_trip_through_serde_json() {
    for value in StationKind::ALL {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(json, format!("\"{}\"", value.as_str()));
        let back: StationKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, *value);
    }
}

#[test]
fn from_str_is_case_insensitive_and_reports_unknown_values() {
    assert_eq!("fb".parse::<StationKind>().unwrap(), StationKind::Fb);
    assert_eq!(
        "broadcast_radio".parse::<SourceType>().unwrap(),
        SourceType::BroadcastRadio
    );
    let err = "NOPE".parse::<StationKind>().unwrap_err();
    assert!(err.to_string().contains("StationKind"));
}
