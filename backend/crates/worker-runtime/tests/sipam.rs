//! Offline SIPAM parser tests. No network and no database are used.

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use worker_runtime::sources::{sipam, wfs};

fn layer(dataset: &str) -> sipam::LayerSpec {
    *sipam::LAYERS
        .iter()
        .find(|layer| layer.dataset == dataset)
        .unwrap_or_else(|| panic!("unknown fixture layer {dataset}"))
}

fn page(bytes: &[u8]) -> wfs::FeatureCollection {
    wfs::parse_page(bytes).expect("fixture is a valid WFS GeoJSON page")
}

fn feature(properties: Value, geometry: Value) -> wfs::Feature {
    serde_json::from_value(json!({
        "type": "Feature",
        "id": "ignored-store-id",
        "geometry": geometry,
        "properties": properties,
    }))
    .unwrap()
}

fn point(lon: f64, lat: f64) -> Value {
    json!({"type": "Point", "coordinates": [lon, lat]})
}

#[test]
fn layer_catalog_is_the_fixed_fourteen_with_exact_feature_types_and_sort_keys() {
    let expected = [
        ("a_view_eez", "EEZ", "full_name,sys_uuid"),
        (
            "a_view_territorial_sea",
            "TERRITORIAL_SEA",
            "full_name,sys_uuid",
        ),
        (
            "a_view_contiguous_zone",
            "CONTIGUOUS_ZONE",
            "full_name,sys_uuid",
        ),
        ("a_view_baseline", "BASELINE", "full_name,baseline_id"),
        ("a_view_coastline", "COASTLINE", "full_name,coastline_id"),
        ("a_view_port", "PORT", "full_name,port_id"),
        ("a_view_roadstead", "ROADSTEAD", "full_name,sys_uuid"),
        ("a_view_marina", "MARINA", "full_name,sys_uuid"),
        (
            "a_view_restricted_zone",
            "RESTRICTED_ZONE",
            "full_name,sys_uuid",
        ),
        (
            "a_view_traffic_route",
            "TRAFFIC_ROUTE",
            "full_name,sys_uuid",
        ),
        ("a_view_wreck", "WRECK", "full_name,sys_uuid"),
        (
            "a_view_cable_pipeline_permit",
            "CABLE_PIPELINE",
            "full_name,sys_uuid",
        ),
        (
            "a_view_construction_safety_zone",
            "SAFETY_ZONE",
            "full_name,sys_uuid",
        ),
        ("Morskie_farmy_wiatrowe", "WIND_FARM", "full_name,sys_uuid"),
    ];
    assert_eq!(sipam::LAYERS.len(), expected.len());
    for (layer, (dataset, feature_type, sort_by)) in sipam::LAYERS.iter().zip(expected) {
        assert_eq!(layer.dataset, dataset);
        assert_eq!(layer.feature_type, feature_type);
        assert_eq!(layer.sort_by, sort_by, "sort key for {dataset}");
    }
}

#[test]
fn eez_uses_sys_uuid_and_keeps_only_factual_attributes() {
    let collection = page(include_bytes!("fixtures/c12/sipam_eez.json"));
    let parsed = sipam::parse_features(layer("a_view_eez"), &collection.features);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features.len(), 1);

    let feature = &parsed.features[0];
    assert_eq!(feature.dataset, "a_view_eez");
    assert_eq!(feature.feature_type, "EEZ");
    assert_eq!(feature.external_id, "55a2785d-71bf-49f6-8ee8-3bc21ec3206b");
    assert_eq!(
        feature.name.as_deref(),
        Some("Granica wyłączonej Strefy Ekonimicznej RP")
    );
    assert_eq!(feature.name_short, None);
    assert_eq!(feature.status, None);
    assert_eq!(feature.country.as_deref(), Some("PL"));
    assert_eq!(feature.geometry["type"], "MultiPolygon");
    assert_eq!(
        feature.valid_from,
        Some(
            DateTime::parse_from_rfc3339("2020-01-30T23:00:00Z")
                .unwrap()
                .with_timezone(&Utc)
        )
    );
    assert_eq!(feature.valid_to, None);

    let attributes = feature.attributes.as_object().unwrap();
    assert_eq!(attributes["eez_id"], json!("mgm.eez.0000001"));
    assert!(!attributes.contains_key("sys_uuid"));
    assert!(!attributes.contains_key("sys_data_editor_code"));
    for key in ["description", "comments", "notes", "additional_description"] {
        assert!(
            !attributes.contains_key(key),
            "{key} is CC BY-NC-SA and must never be stored"
        );
    }
}

#[test]
fn port_without_sys_uuid_uses_port_id() {
    let collection = page(include_bytes!("fixtures/c12/sipam_port.json"));
    let parsed = sipam::parse_features(layer("a_view_port"), &collection.features);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features.len(), 2);

    let feature = &parsed.features[0];
    assert_eq!(feature.feature_type, "PORT");
    assert_eq!(feature.external_id, "mgm.por.0000058");
    assert_eq!(
        feature.name.as_deref(),
        Some("Port Morski w Kamieniu Pomorskim")
    );
    assert_eq!(
        feature.name_short.as_deref(),
        Some("Port w Kamieniu Pomorskim")
    );
    assert_eq!(feature.status.as_deref(), Some("legal_force"));
    assert_eq!(feature.geometry["type"], "MultiPolygon");

    let attributes = feature.attributes.as_object().unwrap();
    assert_eq!(attributes["port_id"], json!("mgm.por.0000058"));
    assert_eq!(attributes["document_id"], json!("mgm.doc.0002297"));
    assert_eq!(attributes["port_type_code"], json!("morski"));
    assert_eq!(attributes["legal_status"], json!("legal_force"));
    assert!(!attributes.contains_key("description"));
    assert!(!attributes.contains_key("comments"));
    assert!(!attributes.contains_key("notes"));
}

#[test]
fn wreck_point_drops_nc_sa_free_text() {
    let collection = page(include_bytes!("fixtures/c12/sipam_wreck.json"));
    let parsed = sipam::parse_features(layer("a_view_wreck"), &collection.features);
    assert!(parsed.skipped.is_empty());
    let feature = &parsed.features[0];

    assert_eq!(feature.feature_type, "WRECK");
    assert_eq!(
        feature.external_id, "ce5cb6f5-bc01-40d7-9dec-ad71af555089",
        "sys_uuid wins over wreck_id"
    );
    assert_eq!(feature.name.as_deref(), Some("BRK"));
    assert_eq!(feature.status, None);
    assert_eq!(feature.geometry["type"], "Point");

    let attributes = feature.attributes.to_string();
    for marker in [
        "NC-SA-MARKER-DESCRIPTION",
        "NC-SA-MARKER-COMMENTS",
        "NC-SA-MARKER-NOTES",
        "NC-SA-MARKER-ADDITIONAL-DESCRIPTION",
    ] {
        assert!(
            !attributes.contains(marker),
            "NC-SA marker {marker} must never reach attributes"
        );
    }
    assert!(!attributes.contains("\"notes\""));
    assert!(!attributes.contains("\"description\""));
    assert!(!attributes.contains("\"comments\""));
    assert!(!attributes.contains("\"additional_description\""));

    let object = feature.attributes.as_object().unwrap();
    assert_eq!(object["wreck_id"], json!("mgm.wre.0000260"));
    assert_eq!(object["wreck_category_code"], json!(2));
    assert_eq!(object["min_wreck_depth"], json!(4.2));
    assert_eq!(object["surrounding_depth"], json!(5.7));
    assert_eq!(object["length"], json!(35));
    assert_eq!(object["width"], json!(5.6));
    assert_eq!(object["height"], json!(1.5));
    assert_eq!(object["orientation"], json!("060/240"));
}

#[test]
fn domain_id_fallbacks_follow_the_fixed_order() {
    let mut properties = json!({
        "document_id": "mgm.doc.1",
        "eez_id": "mgm.eez.1",
        "port_id": "mgm.por.1",
        "wreck_id": "mgm.wre.1",
    });
    let parse = |properties: Value| {
        sipam::parse_features(
            layer("a_view_wreck"),
            &[feature(properties, point(18.5, 55.0))],
        )
        .features
        .remove(0)
        .external_id
    };

    assert_eq!(parse(properties.clone()), "mgm.eez.1");
    properties.as_object_mut().unwrap().remove("eez_id");
    assert_eq!(parse(properties.clone()), "mgm.por.1");
    properties.as_object_mut().unwrap().remove("port_id");
    assert_eq!(parse(properties.clone()), "mgm.wre.1");
    properties.as_object_mut().unwrap().remove("wreck_id");
    assert_eq!(parse(properties), "mgm.doc.1");
}

#[test]
fn baseline_and_coastline_ids_win_over_a_shared_document_id() {
    let baseline = sipam::parse_features(
        layer("a_view_baseline"),
        &[feature(
            json!({
                "baseline_id": "mgm.bli.1",
                "document_id": "mgm.doc.shared",
            }),
            point(18.5, 55.0),
        )],
    );
    assert_eq!(baseline.features[0].external_id, "mgm.bli.1");

    let coastline = sipam::parse_features(
        layer("a_view_coastline"),
        &[feature(
            json!({
                "coastline_id": "ums.coa.1",
                "document_id": "ums.doc.shared",
            }),
            point(18.5, 55.0),
        )],
    );
    assert_eq!(coastline.features[0].external_id, "ums.coa.1");
}

#[test]
fn fallback_id_is_the_layer_plus_a_stable_geometry_hash() {
    let mut row: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/sipam_wreck.json")).unwrap();
    let properties = row["features"][0]["properties"].as_object_mut().unwrap();
    properties.remove("sys_uuid");
    properties.remove("wreck_id");
    properties.remove("document_id");

    let parse = |row: &Value| {
        let collection: wfs::FeatureCollection = serde_json::from_value(row.clone()).unwrap();
        sipam::parse_features(layer("a_view_wreck"), &collection.features)
            .features
            .remove(0)
            .external_id
    };

    let first = parse(&row);
    let prefix = "a_view_wreck:";
    assert!(first.starts_with(prefix), "unexpected id {first}");
    let hash = &first[prefix.len()..];
    assert_eq!(hash.len(), 64);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first, parse(&row), "the fallback is deterministic");

    row["features"][0]["geometry"]["coordinates"][0] = json!(14.28);
    assert_ne!(first, parse(&row), "a moved geometry changes the id");
}

#[test]
fn invalid_geometry_is_skipped_with_a_reason() {
    let features = vec![
        feature(json!({"sys_uuid": "null-geometry"}), Value::Null),
        feature(
            json!({"sys_uuid": "projected"}),
            point(500_000.0, 700_000.0),
        ),
        feature(
            json!({"sys_uuid": "empty"}),
            json!({"type": "Point", "coordinates": []}),
        ),
        feature(json!({"sys_uuid": "good"}), point(18.5, 55.0)),
    ];
    let parsed = sipam::parse_features(layer("a_view_wreck"), &features);
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(parsed.features[0].external_id, "good");
    assert_eq!(parsed.skipped.len(), 3);
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("geometry")),
        "skips carry a reason: {:?}",
        parsed.skipped
    );
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("outside")),
        "projected coordinates are rejected: {:?}",
        parsed.skipped
    );
}

#[test]
fn name_and_status_fall_back_to_the_factual_columns() {
    let features = vec![
        feature(
            json!({
                "short_name": "Farm A",
                "status_group": "planning",
                "status_explanation": "awarded",
                "target_mw": 1560,
                "owf_id": "mgm.owf.1",
                "n_turbines": 44,
                "n_rotorblades": 3,
                "hub_height": 270,
                "rotor_diameter": 240,
                "area_calculated": 41.21,
                "area_official": 41.25,
                "target_year": 2027,
                "date": "2021-10-19T22:00:00Z",
                "foundation_technique": "grounded_monopile",
                "hammerblow_energy": 1200,
                "version": "2021",
                "mitigation": "free-text mitigation must be dropped",
            }),
            json!({"type": "MultiPolygon", "coordinates": [[[[18.0, 55.0], [18.1, 55.0], [18.1, 55.1], [18.0, 55.0]]]]}),
        ),
        feature(
            json!({
                "full_name": "Preferred",
                "short_name": "Short",
                "legal_status": "legal_force",
                "status": "active",
            }),
            point(18.5, 55.0),
        ),
    ];
    let parsed = sipam::parse_features(layer("Morskie_farmy_wiatrowe"), &features);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features[0].name.as_deref(), Some("Farm A"));
    assert_eq!(parsed.features[0].name_short.as_deref(), Some("Farm A"));
    assert_eq!(parsed.features[0].status.as_deref(), Some("planning"));
    let attributes = parsed.features[0].attributes.as_object().unwrap();
    assert_eq!(attributes["target_mw"], json!(1560));
    assert_eq!(attributes["owf_id"], json!("mgm.owf.1"));
    assert_eq!(attributes["n_turbines"], json!(44));
    assert_eq!(attributes["n_rotorblades"], json!(3));
    assert_eq!(attributes["hub_height"], json!(270));
    assert_eq!(attributes["rotor_diameter"], json!(240));
    assert_eq!(attributes["area_calculated"], json!(41.21));
    assert_eq!(attributes["area_official"], json!(41.25));
    assert_eq!(attributes["target_year"], json!(2027));
    assert_eq!(
        attributes["foundation_technique"],
        json!("grounded_monopile")
    );
    assert_eq!(attributes["hammerblow_energy"], json!(1200));
    assert_eq!(attributes["version"], json!("2021"));
    assert_eq!(attributes["date"], json!("2021-10-19T22:00:00Z"));
    assert!(!attributes.contains_key("mitigation"));
    assert!(!attributes.contains_key("status_explanation"));

    assert_eq!(parsed.features[1].name.as_deref(), Some("Preferred"));
    assert_eq!(parsed.features[1].name_short.as_deref(), Some("Short"));
    assert_eq!(parsed.features[1].status.as_deref(), Some("legal_force"));
}

#[test]
fn endpoint_validation_requires_the_canonical_host() {
    assert!(
        sipam::validate_endpoint("https://ogc.sipam.gov.pl/geoserver/SIPAM/ows").is_ok(),
        "the canonical WFS host is allowed"
    );
    assert!(
        sipam::validate_endpoint("http://127.0.0.1:8080/geoserver/SIPAM/ows").is_ok(),
        "loopback endpoints are allowed for offline tests"
    );

    let error = sipam::validate_endpoint("https://sipam.gov.pl/geoserver/SIPAM/ows")
        .expect_err("the sipam.gov.pl alias serves an HTML homepage");
    assert!(
        error.to_string().contains("ogc.sipam.gov.pl"),
        "unexpected error: {error}"
    );

    let error = sipam::validate_endpoint("https://example.com/geoserver/SIPAM/ows")
        .expect_err("only the SIPAM canonical host is allowed");
    assert!(
        error.to_string().contains("ogc.sipam.gov.pl"),
        "unexpected error: {error}"
    );

    let error = sipam::validate_endpoint("http://ogc.sipam.gov.pl/geoserver/SIPAM/ows")
        .expect_err("the production host must use HTTPS");
    assert!(
        error.to_string().contains("https"),
        "unexpected error: {error}"
    );
}

#[test]
fn drops_sipam_minus_9999_numeric_null_sentinels() {
    let features = vec![feature(
        json!({
            "wreck_id": "mgm.wre.sentinel",
            "min_wreck_depth": -9999,
            "length": -9999,
            "width": -9999,
            "height": -9999,
            "surrounding_depth": 42.0,
            "short_name": "Sentinel wreck",
        }),
        point(18.5, 55.0),
    )];
    let parsed = sipam::parse_features(layer("a_view_wreck"), &features);
    let attributes = parsed.features[0].attributes.as_object().unwrap();

    assert!(!attributes.contains_key("min_wreck_depth"));
    assert!(!attributes.contains_key("length"));
    assert!(!attributes.contains_key("width"));
    assert!(!attributes.contains_key("height"));
    assert_eq!(attributes["surrounding_depth"], json!(42.0));
}
