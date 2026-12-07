//! Unit tests for the SatNOGS satellite/transmitter adapters.
//!
//! Fixtures mirror the exact keys returned by `db.satnogs.org`, including a
//! six-digit NORAD ID, the null-NORAD row, a point transmitter with null high
//! bounds, and a transponder with both bounds. No network is required.

use worker_runtime::sources::satnogs::{map_status, parse_satellites, parse_transmitters};

const SATELLITES: &str = r#"[
  {
    "sat_id": "XSKZ-5603-1870-9019-3066",
    "norad_cat_id": 25544,
    "norad_follow_id": null,
    "name": "ISS",
    "names": "ZARYA, RS0ISS, NA1SS",
    "image": "satellites/ISS.jpg",
    "status": "in orbit",
    "decayed": null,
    "launched": "1998-11-20T00:00:00Z",
    "website": "https://www.nasa.gov/mission_pages/station/main/index.html",
    "operator": "None",
    "countries": "RU,US",
    "updated": "2025-08-01T05:17:04.759872Z",
    "is_frequency_violator": false
  },
  {
    "sat_id": "HHSS-6325-1344-4603-7774",
    "norad_cat_id": 7530,
    "norad_follow_id": null,
    "name": "OSCAR 7",
    "names": "AO-7, AMSAT OSCAR 7",
    "status": "re-entered",
    "decayed": "2026-01-02T00:00:00Z",
    "launched": "1974-11-15T00:00:00Z",
    "website": "",
    "operator": "AMSAT",
    "countries": "US"
  },
  {
    "sat_id": "UNLT-7458-6697-2171-0383",
    "norad_cat_id": 101096,
    "norad_follow_id": null,
    "name": "SIDLOC PQ-06",
    "names": "",
    "status": "in orbit",
    "decayed": null,
    "launched": "2026-10-01T18:32:00Z",
    "website": "https://example.test/sidloc",
    "operator": "None",
    "countries": "",
    "norad_follow_id": 48956
  },
  {
    "sat_id": "NO-NORAD",
    "norad_cat_id": null,
    "name": "Unknown object",
    "names": "",
    "status": "future",
    "decayed": null,
    "launched": null,
    "website": "",
    "operator": "None",
    "countries": ""
  }
]"#;

const TRANSMITTERS: &str = r#"[
  {
    "uuid": "ZJxCeQmih9zDfYNVrB4wRN",
    "description": "Mode V APRS",
    "alive": true,
    "type": "Transceiver",
    "uplink_low": 145825000,
    "uplink_high": null,
    "uplink_drift": null,
    "uplink_drifted": 145825000,
    "downlink_low": 145825000,
    "downlink_high": null,
    "downlink_drift": null,
    "downlink_drifted": 145825000,
    "mode": "AFSK",
    "mode_id": 49,
    "uplink_mode": "AFSK",
    "invert": false,
    "baud": 1200.0,
    "sat_id": "XSKZ-5603-1870-9019-3066",
    "norad_cat_id": 25544,
    "status": "active",
    "updated": "2019-06-16T08:49:33.586159Z",
    "citation": "https://spaceflight.nasa.gov/station/reference/radio/",
    "service": "Unknown",
    "iaru_coordination": "N/A",
    "iaru_coordination_url": "",
    "frequency_violation": false,
    "unconfirmed": false,
    "params": null
  },
  {
    "uuid": "aBrZNKzhZH4gguH8F75o86",
    "description": "Mode V/A (A) Lin SSB",
    "alive": true,
    "type": "Transponder",
    "uplink_low": 145850000,
    "uplink_high": 145950000,
    "uplink_drift": null,
    "uplink_drifted": 145850000,
    "downlink_low": 29400000,
    "downlink_high": 29500000,
    "downlink_drift": null,
    "downlink_drifted": 29400000,
    "mode": "USB",
    "mode_id": 9,
    "uplink_mode": "USB",
    "invert": true,
    "baud": null,
    "sat_id": "HHSS-6325-1344-4603-7774",
    "norad_cat_id": 7530,
    "status": "inactive",
    "updated": "2019-11-07T00:01:17.910526Z",
    "citation": "https://www.amsat.org/two-way-satellites/ao-7/",
    "service": "Amateur",
    "iaru_coordination": "N/A",
    "iaru_coordination_url": "",
    "frequency_violation": true,
    "unconfirmed": true
  },
  {
    "uuid": "NpCtq9LBp2YY9Sy5sCVm65",
    "description": "Mode U - SIDLOC Beacon",
    "alive": true,
    "type": "Transmitter",
    "uplink_low": null,
    "uplink_high": null,
    "uplink_drift": null,
    "uplink_drifted": null,
    "downlink_low": 401500000,
    "downlink_high": 401500000,
    "downlink_drift": null,
    "downlink_drifted": 401500000,
    "mode": "SIDLOC",
    "mode_id": 99,
    "uplink_mode": 4,
    "invert": false,
    "baud": 0.0,
    "sat_id": "UNLT-7458-6697-2171-0383",
    "norad_cat_id": null,
    "status": "active",
    "updated": "2026-10-04T07:25:29.995578Z",
    "citation": "Satellite Team",
    "service": "Unknown",
    "iaru_coordination": "N/A",
    "iaru_coordination_url": "",
    "frequency_violation": false,
    "unconfirmed": false
  }
]"#;

#[test]
fn parses_satellites_and_maps_display_statuses() {
    let satellites = parse_satellites(SATELLITES.as_bytes()).expect("satellites parse");
    assert_eq!(satellites.len(), 4);

    let iss = &satellites[0];
    assert_eq!(iss.sat_id, "XSKZ-5603-1870-9019-3066");
    assert_eq!(iss.norad_cat_id, Some(25544));
    assert_eq!(iss.name, "ISS");
    assert_eq!(iss.alt_names.as_deref(), Some("ZARYA, RS0ISS, NA1SS"));
    assert_eq!(iss.status, "IN_ORBIT");
    assert_eq!(
        iss.launched,
        Some(chrono::NaiveDate::from_ymd_opt(1998, 11, 20).unwrap())
    );
    assert_eq!(iss.decayed, None);
    assert_eq!(
        iss.operator, None,
        "the literal `None` is normalized to NULL"
    );
    assert_eq!(iss.countries.as_deref(), Some("RU,US"));

    let oscar = &satellites[1];
    assert_eq!(oscar.status, "RE_ENTERED");
    assert_eq!(
        oscar.decayed,
        Some(chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap())
    );
    assert_eq!(
        oscar.website, None,
        "an empty website is normalized to NULL"
    );

    let sidloc = &satellites[2];
    assert_eq!(sidloc.norad_cat_id, Some(101_096));
    assert_eq!(sidloc.alt_names, None);
    assert_eq!(sidloc.countries, None);
    assert_eq!(
        sidloc.website.as_deref(),
        Some("https://example.test/sidloc")
    );

    let unknown = &satellites[3];
    assert_eq!(
        unknown.norad_cat_id, None,
        "the null-NORAD row is preserved"
    );
    assert_eq!(unknown.status, "FUTURE");
}

#[test]
fn parses_transmitters_and_preserves_nullable_frequency_fields() {
    let transmitters = parse_transmitters(TRANSMITTERS.as_bytes()).expect("transmitters parse");
    assert_eq!(transmitters.len(), 3);

    let aprs = &transmitters[0];
    assert_eq!(aprs.source_uuid, "ZJxCeQmih9zDfYNVrB4wRN");
    assert_eq!(aprs.description, "Mode V APRS");
    assert_eq!(aprs.transmitter_type, "Transceiver");
    assert_eq!(aprs.mode.as_deref(), Some("AFSK"));
    assert_eq!(aprs.mode_id, Some(49));
    assert_eq!(aprs.uplink_mode.as_deref(), Some("AFSK"));
    assert_eq!(aprs.uplink_low_hz, Some(145_825_000));
    assert_eq!(aprs.uplink_high_hz, None, "a null high bound is a point");
    assert_eq!(aprs.downlink_low_hz, Some(145_825_000));
    assert_eq!(aprs.downlink_high_hz, None);
    assert_eq!(aprs.baud, Some(1200.0));
    assert_eq!(aprs.status, "active");
    assert_eq!(aprs.sat_id.as_deref(), Some("XSKZ-5603-1870-9019-3066"));
    assert_eq!(aprs.norad_cat_id, Some(25544));
    assert!(aprs.source_updated_at.is_some());

    let transponder = &transmitters[1];
    assert_eq!(transponder.transmitter_type, "Transponder");
    assert_eq!(transponder.uplink_high_hz, Some(145_950_000));
    assert_eq!(transponder.downlink_high_hz, Some(29_500_000));
    assert_eq!(transponder.baud, None);
    assert!(transponder.invert);
    assert!(transponder.frequency_violation);
    assert!(transponder.unconfirmed);

    let beacon = &transmitters[2];
    assert_eq!(beacon.uplink_low_hz, None);
    assert_eq!(beacon.downlink_low_hz, Some(401_500_000));
    assert_eq!(beacon.downlink_high_hz, Some(401_500_000));
    assert_eq!(beacon.baud, Some(0.0), "CW baud 0.0 is preserved");
    assert_eq!(
        beacon.uplink_mode.as_deref(),
        Some("4"),
        "a numeric uplink_mode is accepted"
    );
    assert_eq!(
        beacon.norad_cat_id, None,
        "the sat_id fallback is available"
    );
}

#[test]
fn invalid_and_empty_snapshots_are_rejected() {
    let error = parse_satellites(b"not json").expect_err("invalid JSON");
    assert!(error.to_string().contains("valid JSON"), "{error}");

    let error = parse_satellites(b"[]").expect_err("empty satellites");
    assert!(error.to_string().contains("no rows"), "{error}");

    let error = parse_transmitters(b"[]").expect_err("empty transmitters");
    assert!(error.to_string().contains("no rows"), "{error}");
}

#[test]
fn status_mapping_handles_the_source_allowlist() {
    assert_eq!(map_status(Some("in orbit")), "IN_ORBIT");
    assert_eq!(map_status(Some("re-entered")), "RE_ENTERED");
    assert_eq!(map_status(Some("future")), "FUTURE");
    assert_eq!(map_status(Some("launch failed")), "LAUNCH_FAILED");
    assert_eq!(map_status(Some("something else")), "UNKNOWN");
    assert_eq!(map_status(None), "UNKNOWN");
}
