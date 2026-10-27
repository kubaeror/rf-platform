use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, NetworkType,
    Polarization, RegistryType, SourceType, StationKind, StationStatus,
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
