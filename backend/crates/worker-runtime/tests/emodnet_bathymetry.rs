//! Offline EMODnet Bathymetry parser tests. No network and no database are used.

use serde_json::{Value, json};
use worker_runtime::sources::{emodnet_bathymetry, wfs};

fn page(bytes: &[u8]) -> wfs::FeatureCollection {
    wfs::parse_page(bytes).expect("fixture is a valid WFS GeoJSON page")
}

fn feature(id: Option<&str>, properties: Value, geometry: Value) -> wfs::Feature {
    let mut value = json!({
        "type": "Feature",
        "geometry": geometry,
        "properties": properties,
    });
    if let Some(id) = id {
        value["id"] = json!(id);
    }
    serde_json::from_value(value).unwrap()
}

fn line() -> Value {
    json!({"type": "LineString", "coordinates": [[18.0, 55.0], [18.1, 55.1]]})
}

#[test]
fn layer_metadata_is_the_fixed_dtm_2024_contour_request() {
    assert_eq!(emodnet_bathymetry::SOURCE, "EMODNET_BATHY");
    assert_eq!(emodnet_bathymetry::DATASET_VERSION, "DTM_2024");
    assert_eq!(emodnet_bathymetry::LAYER, "emodnet:contours");
    assert_eq!(
        emodnet_bathymetry::DEFAULT_ENDPOINT,
        "https://ows.emodnet-bathymetry.eu/wfs"
    );
    assert_eq!(emodnet_bathymetry::BBOX, "13.5,53.0,20.0,55.5,EPSG:4326");
    assert_eq!(emodnet_bathymetry::ENVELOPE, (10.0, 53.0, 25.0, 56.5));
    assert_eq!(emodnet_bathymetry::MIN_FEATURES, 20);
    assert_eq!(emodnet_bathymetry::LICENSE, "CC BY 4.0");
    assert_eq!(
        emodnet_bathymetry::ATTRIBUTION,
        "EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry \
         (DTM 2024). CC BY 4.0. Not for navigation."
    );
    assert!(
        emodnet_bathymetry::ATTRIBUTION.contains("Not for navigation"),
        "the navigation warning is part of the stored attribution"
    );
    assert!(emodnet_bathymetry::USER_AGENT_VALUE.starts_with("rf-platform-"));
}

#[test]
fn layer_url_requests_the_contours_bbox_in_epsg_4326() {
    let url = emodnet_bathymetry::layer_url("https://ows.emodnet-bathymetry.eu/wfs")
        .expect("valid endpoint");
    let url = reqwest::Url::parse(&url).unwrap();
    let params: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(url.path(), "/wfs");
    assert_eq!(params["service"], "WFS");
    assert_eq!(params["version"], "2.0.0");
    assert_eq!(params["request"], "GetFeature");
    assert_eq!(params["typeName"], "emodnet:contours");
    assert_eq!(params["outputFormat"], "application/json");
    assert_eq!(params["srsName"], "EPSG:4326");
    assert_eq!(params["bbox"], "13.5,53.0,20.0,55.5,EPSG:4326");
    assert_eq!(params["count"], "500");
    assert_eq!(params["startIndex"], "0");
}

#[test]
fn fixture_contours_use_the_feature_id_and_integer_elevation() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_bathy.json"));
    assert_eq!(collection.number_matched, 27);
    let parsed = emodnet_bathymetry::parse_features(&collection.features);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features.len(), 2);

    let first = &parsed.features[0];
    assert_eq!(first.external_id, "DTM_2024:contours.19107");
    assert_eq!(first.elevation_m, 50);
    assert_eq!(first.geometry["type"], "LineString");
    assert!(first.geometry["coordinates"].as_array().unwrap().len() >= 2);

    let second = &parsed.features[1];
    assert_eq!(second.external_id, "DTM_2024:contours.19108");
    assert_eq!(second.elevation_m, 50);
    assert_ne!(
        first.geometry, second.geometry,
        "the two fixture contours must be distinct geometries"
    );
    assert_ne!(
        first.geometry["coordinates"], second.geometry["coordinates"],
        "the second fixture row is the distinct contours.19108 source geometry"
    );
}

#[test]
fn a_feature_without_an_id_falls_back_to_elevation_and_a_stable_hash() {
    let mut row: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_bathy.json")).unwrap();
    row["features"][0].as_object_mut().unwrap().remove("id");

    let parse = |row: &Value| {
        let collection: wfs::FeatureCollection = serde_json::from_value(row.clone()).unwrap();
        emodnet_bathymetry::parse_features(&collection.features)
            .features
            .remove(0)
            .external_id
    };

    let first = parse(&row);
    let prefix = "elevation_m:50:";
    assert!(first.starts_with(prefix), "unexpected id {first}");
    let hash = &first[prefix.len()..];
    assert_eq!(hash.len(), 64);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first, parse(&row), "the fallback is deterministic");

    row["features"][0]["geometry"]["coordinates"][0][0] = json!(19.0);
    assert_ne!(first, parse(&row), "a moved contour changes the id");

    row["features"][0]["geometry"]["coordinates"][0][0] = json!(15.2986);
    row["features"][0]["properties"]["elevation"] = json!(25);
    let changed_elevation = parse(&row);
    assert!(
        changed_elevation.starts_with("elevation_m:25:"),
        "the fallback includes elevation_m: {changed_elevation}"
    );
    assert_ne!(
        first, changed_elevation,
        "a different elevation changes the fallback id"
    );
}

#[test]
fn elevation_must_be_present_and_integral() {
    let features = vec![
        feature(Some("contours.1"), json!({"elevation": 25}), line()),
        feature(Some("contours.2"), json!({"elevation": -10}), line()),
        feature(Some("contours.3"), json!({"elevation": 50.0}), line()),
        feature(Some("contours.4"), json!({}), line()),
        feature(Some("contours.5"), json!({"elevation": 50.5}), line()),
        feature(Some("contours.6"), json!({"elevation": "50"}), line()),
        feature(Some("contours.7"), json!({"elevation": null}), line()),
    ];
    let parsed = emodnet_bathymetry::parse_features(&features);
    let values: Vec<_> = parsed
        .features
        .iter()
        .map(|contour| (contour.external_id.as_str(), contour.elevation_m))
        .collect();
    assert_eq!(
        values,
        vec![
            ("DTM_2024:contours.1", 25),
            ("DTM_2024:contours.2", -10),
            ("DTM_2024:contours.3", 50),
        ]
    );
    assert_eq!(parsed.skipped.len(), 4);
    assert!(
        parsed
            .skipped
            .iter()
            .all(|skip| skip.reason.contains("elevation")),
        "every skip names the elevation: {:?}",
        parsed.skipped
    );
}

#[test]
fn invalid_geometry_is_skipped_with_a_reason() {
    let features = vec![
        feature(Some("contours.null"), json!({"elevation": 50}), Value::Null),
        feature(
            Some("contours.point"),
            json!({"elevation": 50}),
            json!({"type": "Point", "coordinates": [18.0, 55.0]}),
        ),
        feature(
            Some("contours.projected"),
            json!({"elevation": 50}),
            json!({"type": "LineString", "coordinates": [[500_000.0, 700_000.0], [500_001.0, 700_001.0]]}),
        ),
        feature(
            Some("contours.outside"),
            json!({"elevation": 50}),
            json!({"type": "LineString", "coordinates": [[5.0, 45.0], [5.1, 45.1]]}),
        ),
        feature(
            Some("contours.empty"),
            json!({"elevation": 50}),
            json!({"type": "LineString", "coordinates": []}),
        ),
        feature(
            Some("contours.3d"),
            json!({"elevation": 50}),
            json!({"type": "LineString", "coordinates": [[18.0, 55.0, 3.5], [18.1, 55.1, 3.5]]}),
        ),
    ];
    let parsed = emodnet_bathymetry::parse_features(&features);
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(parsed.features[0].external_id, "DTM_2024:contours.3d");
    assert_eq!(parsed.skipped.len(), 5);
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("outside")),
        "projected/out-of-envelope coordinates are rejected: {:?}",
        parsed.skipped
    );
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("LineString")),
        "the table only accepts LineStrings: {:?}",
        parsed.skipped
    );
}

#[test]
fn a_line_with_two_identical_positions_is_skipped() {
    let features = vec![feature(
        Some("contours.degenerate"),
        json!({"elevation": 50}),
        json!({
            "type": "LineString",
            "coordinates": [[15.0, 55.0], [15.0, 55.0]],
        }),
    )];
    let parsed = emodnet_bathymetry::parse_features(&features);
    assert!(parsed.features.is_empty());
    assert_eq!(parsed.skipped.len(), 1);
    assert!(
        parsed.skipped[0].reason.contains("distinct"),
        "unexpected reason: {}",
        parsed.skipped[0].reason
    );
}

#[test]
fn endpoint_validation_requires_the_canonical_host() {
    assert!(
        emodnet_bathymetry::validate_endpoint("https://ows.emodnet-bathymetry.eu/wfs").is_ok(),
        "the canonical WFS host is allowed"
    );
    assert!(
        emodnet_bathymetry::validate_endpoint("http://127.0.0.1:8080/wfs").is_ok(),
        "loopback endpoints are allowed for offline tests"
    );

    let error = emodnet_bathymetry::validate_endpoint("https://example.com/wfs")
        .expect_err("only the EMODnet bathymetry host is allowed");
    assert!(
        error.to_string().contains("ows.emodnet-bathymetry.eu"),
        "unexpected error: {error}"
    );

    let error = emodnet_bathymetry::validate_endpoint("http://ows.emodnet-bathymetry.eu/wfs")
        .expect_err("the production host must use HTTPS");
    assert!(
        error.to_string().contains("https"),
        "unexpected error: {error}"
    );
}
