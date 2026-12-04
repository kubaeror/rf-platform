//! Unit tests for the OpenAIP GeoJSON parser.
//!
//! OpenAIP remains disabled and pending legal review. These tests pin the
//! source's stable identity (`properties._id`), metric units, navaid kHz/MHz
//! units, airspace flight levels, and directional runways without touching the
//! network or database.

use worker_runtime::sources::openaip::{parse_airports, parse_airspaces, parse_navaids};

const AIRPORTS: &str = r#"{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "id": 1,
      "geometry": {"type": "Point", "coordinates": [20.07028, 50.02278]},
      "properties": {
        "_id": "62614a3acb27f42509443fbb",
        "name": "KRAKÓW BAZA LPR",
        "type": 7,
        "country": "PL",
        "elevation": {"value": 197, "unit": 0, "referenceDatum": 1},
        "icaoCode": "EPKX"
      }
    },
    {
      "type": "Feature",
      "id": 2,
      "geometry": {"type": "Point", "coordinates": [19.00202, 49.805]},
      "properties": {
        "_id": "62614f3e4b027aab592ae238",
        "name": "ALEKSANDROWICE K/BIELSKA BIAŁEJ",
        "icaoCode": "EPBA",
        "type": 2,
        "country": "PL",
        "elevation": {"value": 401, "unit": 0, "referenceDatum": 1},
        "frequencies": [
          {"value": "118.330", "unit": 2, "type": 16, "name": "BIELSKO RADIO", "primary": true, "publicUse": true, "_id": "685c3d8a9733f4c955d5f66d"}
        ],
        "runways": [
          {"designator": "04", "trueHeading": 36, "surface": {"composition": [2], "mainComposite": 2}, "dimension": {"length": {"value": 540, "unit": 0}, "width": {"value": 50, "unit": 0}}, "_id": "685c3d8a9733f4c955d5f66e"},
          {"designator": "22", "trueHeading": 216, "surface": {"composition": [2], "mainComposite": 2}, "dimension": {"length": {"value": 540, "unit": 0}, "width": {"value": 50, "unit": 0}}, "_id": "685c3d8a9733f4c955d5f66f"},
          {"designator": "09", "trueHeading": 87, "surface": {"composition": [2], "mainComposite": 2}, "dimension": {"length": {"value": 560, "unit": 0}, "width": {"value": 100, "unit": 0}}, "_id": "685c3d8a9733f4c955d5f670"},
          {"designator": "27", "trueHeading": 267, "surface": {"composition": [2], "mainComposite": 2}, "dimension": {"length": {"value": 560, "unit": 0}, "width": {"value": 100, "unit": 0}}, "_id": "685c3d8a9733f4c955d5f671"}
        ]
      }
    },
    {
      "type": "Feature",
      "id": 3,
      "geometry": {"type": "Point", "coordinates": [17.88056, 52.80194]},
      "properties": {
        "_id": "62614f3e4b027aab592ae253",
        "name": "ANNOWO",
        "type": 2,
        "country": "PL",
        "elevation": {"value": 107, "unit": 0, "referenceDatum": 1},
        "runways": [
          {"designator": "16", "trueHeading": 158, "dimension": {"length": {"value": 500, "unit": 0}, "width": {"value": 36, "unit": 0}}, "_id": "62614f3e4b027aab592ae254"},
          {"designator": "34", "trueHeading": 338, "dimension": {"length": {"value": 500, "unit": 0}, "width": {"value": 36, "unit": 0}}, "_id": "62614f3e4b027aab592ae255"}
        ]
      }
    }
  ]
}"#;

const NAVAIDS: &str = r#"{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "id": 1,
      "properties": {
        "_id": "62616c4cabdcc7f0ccbbdac5",
        "name": "BYDGOSZCZ",
        "identifier": "BYZ",
        "type": 7,
        "country": "PL",
        "frequency": {"value": "112.700", "unit": 2},
        "elevation": {"value": 67, "unit": 0, "referenceDatum": 1}
      },
      "geometry": {"type": "Point", "coordinates": [17.97167, 53.09833]}
    },
    {
      "type": "Feature",
      "id": 2,
      "properties": {
        "_id": "62616ca5abdcc7f0ccbbe734",
        "name": "DARLOWO",
        "identifier": "S",
        "type": 2,
        "country": "PL",
        "frequency": {"value": "436.000", "unit": 1},
        "elevation": {"value": 40, "unit": 0, "referenceDatum": 1}
      },
      "geometry": {"type": "Point", "coordinates": [16.36864, 54.41464]}
    }
  ]
}"#;

const AIRSPACES: &str = r#"{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "id": 1,
      "properties": {
        "_id": "6742ed15e28b68ef446d39e7",
        "name": "MTMA DĘBLIN",
        "type": 7,
        "icaoClass": 3,
        "country": "PL",
        "upperLimit": {"value": 95, "unit": 6, "referenceDatum": 2},
        "lowerLimit": {"value": 2000, "unit": 1, "referenceDatum": 1}
      },
      "geometry": {
        "type": "Polygon",
        "coordinates": [[[21.66222, 51.4725], [22.15972, 51.32167], [22.3025, 51.33472], [21.66222, 51.4725]]]
      }
    }
  ]
}"#;

#[test]
fn airports_use_properties_id_and_metric_units() {
    let airports = parse_airports(AIRPORTS).expect("airports parse");
    assert_eq!(airports.len(), 3);

    let heliport = &airports[0];
    assert_eq!(
        heliport.external_id, "62614a3acb27f42509443fbb",
        "properties._id is stable, not the sequential Feature.id"
    );
    assert_eq!(heliport.ident.as_deref(), Some("EPKX"));
    assert_eq!(heliport.icao.as_deref(), Some("EPKX"));
    assert_eq!(heliport.airport_type.as_deref(), Some("Heliport Civil"));
    assert_eq!(heliport.elevation_m, Some(197.0), "elevation is metres");
    assert_eq!(heliport.latitude, Some(50.02278));
    assert_eq!(heliport.longitude, Some(20.07028));
}

#[test]
fn airport_frequencies_and_directional_runways_are_normalized() {
    let airports = parse_airports(AIRPORTS).expect("airports parse");
    let bielsko = &airports[1];

    assert_eq!(bielsko.frequencies.len(), 1);
    assert_eq!(bielsko.frequencies[0].frequency_hz, 118_330_000);
    assert_eq!(
        bielsko.frequencies[0].frequency_type.as_deref(),
        Some("Radio")
    );
    assert_eq!(
        bielsko.frequencies[0].description.as_deref(),
        Some("BIELSKO RADIO")
    );

    assert_eq!(
        bielsko.runways.len(),
        2,
        "04/22 and 09/27 pair into two physical runways"
    );
    let first = &bielsko.runways[0];
    assert_eq!(first.le_ident.as_deref(), Some("04"));
    assert_eq!(first.le_heading, Some(36.0));
    assert_eq!(first.he_ident.as_deref(), Some("22"));
    assert_eq!(first.he_heading, Some(216.0));
    assert_eq!(first.length_m, Some(540.0));
    assert_eq!(first.width_m, Some(50.0));
    assert_eq!(first.surface.as_deref(), Some("Grass"));
    assert!(
        first.external_id == "685c3d8a9733f4c955d5f66e"
            || first.external_id == "685c3d8a9733f4c955d5f66f",
        "runway identity comes from an OpenAIP runway _id"
    );

    let runway_16 = &airports[2].runways[0];
    assert_eq!(runway_16.le_ident.as_deref(), Some("16"));
    assert_eq!(runway_16.he_ident.as_deref(), Some("34"));
}

#[test]
fn navaids_read_the_per_row_frequency_unit() {
    let navaids = parse_navaids(NAVAIDS).expect("navaids parse");
    assert_eq!(navaids.len(), 2);

    assert_eq!(navaids[0].external_id, "62616c4cabdcc7f0ccbbdac5");
    assert_eq!(navaids[0].frequency_hz, 112_700_000, "unit 2 is MHz");
    assert_eq!(navaids[0].navaid_type.as_deref(), Some("DVOR-DME"));
    assert_eq!(navaids[0].elevation_m, Some(67.0));

    assert_eq!(navaids[1].frequency_hz, 436_000, "unit 1 is kHz");
    assert_eq!(navaids[1].navaid_type.as_deref(), Some("NDB"));
}

#[test]
fn airspace_limits_convert_metres_feet_and_flight_levels() {
    let airspaces = parse_airspaces(AIRSPACES).expect("airspaces parse");
    assert_eq!(airspaces.len(), 1);
    let tma = &airspaces[0];

    assert_eq!(tma.external_id, "6742ed15e28b68ef446d39e7");
    assert_eq!(tma.name, "MTMA DĘBLIN");
    assert_eq!(tma.airspace_type.as_deref(), Some("TMA"));
    assert_eq!(tma.airspace_class.as_deref(), Some("D"));
    assert_eq!(tma.lower_raw["unit"], 1);
    assert_eq!(tma.upper_raw["unit"], 6);
    let lower = tma.lower_limit_m.expect("lower limit");
    assert!((lower - 609.6).abs() < 0.001, "2000 ft: {lower}");
    let upper = tma.upper_limit_m.expect("upper limit");
    assert!((upper - 2895.6).abs() < 0.001, "FL95: {upper}");
    assert_eq!(tma.geometry["type"], "Polygon");
}

#[test]
fn airspace_type_and_class_codes_cover_the_full_schema() {
    let raw = AIRSPACES.replace(r#""type": 7"#, r#""type": 4"#);
    let raw = raw.replace(r#""icaoClass": 3"#, r#""icaoClass": 8"#);
    let airspaces = parse_airspaces(&raw).expect("airspaces parse");
    assert_eq!(airspaces[0].airspace_type.as_deref(), Some("CTR"));
    assert_eq!(airspaces[0].airspace_class.as_deref(), Some("SUA"));
}

#[test]
fn parallel_runways_are_paired_by_suffix_not_just_heading() {
    let raw = r#"{
      "type": "FeatureCollection",
      "features": [
        {
          "type": "Feature",
          "id": 1,
          "geometry": {"type": "Point", "coordinates": [21.0, 52.1]},
          "properties": {
            "_id": "airport-parallel",
            "name": "PARALLEL AIRFIELD",
            "type": 2,
            "country": "PL",
            "runways": [
              {"designator": "07L", "trueHeading": 70, "dimension": {"length": {"value": 800, "unit": 0}, "width": {"value": 30, "unit": 0}}, "_id": "rw-07l"},
              {"designator": "25R", "trueHeading": 250, "dimension": {"length": {"value": 800, "unit": 0}, "width": {"value": 30, "unit": 0}}, "_id": "rw-25r"},
              {"designator": "07R", "trueHeading": 70, "dimension": {"length": {"value": 900, "unit": 0}, "width": {"value": 30, "unit": 0}}, "_id": "rw-07r"},
              {"designator": "25L", "trueHeading": 250, "dimension": {"length": {"value": 900, "unit": 0}, "width": {"value": 30, "unit": 0}}, "_id": "rw-25l"}
            ]
          }
        }
      ]
    }"#;

    let airports = parse_airports(raw).expect("parallel runway airport parses");
    assert_eq!(airports.len(), 1);
    let runways = &airports[0].runways;
    assert_eq!(
        runways.len(),
        2,
        "07L/25R and 07R/25L are two physical runways"
    );

    let pairs: Vec<(Option<&str>, Option<&str>)> = runways
        .iter()
        .map(|runway| (runway.le_ident.as_deref(), runway.he_ident.as_deref()))
        .collect();
    assert!(pairs.contains(&(Some("07L"), Some("25R"))), "{pairs:?}");
    assert!(pairs.contains(&(Some("07R"), Some("25L"))), "{pairs:?}");
}

#[test]
fn a_feature_without_properties_id_is_skipped() {
    let raw = r#"{
      "type": "FeatureCollection",
      "features": [
        {"type": "Feature", "id": 99, "properties": {"name": "No id", "type": 7}, "geometry": {"type": "Polygon", "coordinates": [[[21.0, 52.0], [21.1, 52.0], [21.1, 52.1], [21.0, 52.0]]]}}
      ]
    }"#;
    let airspaces = parse_airspaces(raw).expect("airspaces parse");
    assert!(
        airspaces.is_empty(),
        "Feature.id is not a stable identity and must not be used"
    );
}
