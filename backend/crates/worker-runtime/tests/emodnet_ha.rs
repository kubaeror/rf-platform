//! Offline EMODnet Human Activities parser tests. No network and no database.

use serde_json::{Value, json};
use worker_runtime::sources::{emodnet_ha, wfs};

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

fn layer(dataset: &str) -> emodnet_ha::LayerSpec {
    *emodnet_ha::LAYERS
        .iter()
        .find(|layer| layer.dataset == dataset)
        .unwrap_or_else(|| panic!("unknown layer {dataset}"))
}

fn point(lon: f64, lat: f64) -> Value {
    json!({"type": "Point", "coordinates": [lon, lat]})
}

#[test]
fn layer_metadata_matches_the_c12a_contract() {
    assert_eq!(emodnet_ha::SOURCE, "EMODNET_HA");
    assert_eq!(
        emodnet_ha::DEFAULT_ENDPOINT,
        "https://ows.emodnet-humanactivities.eu/wfs"
    );
    assert_eq!(emodnet_ha::REQUIRED_HOST, "ows.emodnet-humanactivities.eu");
    assert_eq!(emodnet_ha::LICENSE, "CC BY 4.0");
    assert_eq!(
        emodnet_ha::ATTRIBUTION,
        "This data was downloaded from the EMODnet Portal \
         (https://emodnet.ec.europa.eu/en/). Data originator per layer. \
         CC BY 4.0."
    );
    assert_eq!(emodnet_ha::ENVELOPE, (10.0, 53.0, 25.0, 56.5));
    assert_eq!(emodnet_ha::PAGE_SIZE, 100);
    assert_eq!(emodnet_ha::CONFIDENCE, "MEDIUM");
    assert!(emodnet_ha::USER_AGENT_VALUE.starts_with("rf-platform-emodnet-ha"));

    let expected = [
        (
            "windfarms",
            "emodnet:windfarms",
            "WIND_FARM_POINT",
            "country='Poland'",
            10,
            emodnet_ha::GeometryKind::Point,
        ),
        (
            "windfarmspoly",
            "emodnet:windfarmspoly",
            "WIND_FARM_AREA",
            "country='Poland'",
            3,
            emodnet_ha::GeometryKind::Polygon,
        ),
        (
            "pipelines",
            "emodnet:pipelines",
            "PIPELINE",
            "country='Poland'",
            5,
            emodnet_ha::GeometryKind::Line,
        ),
        (
            "portlocations",
            "emodnet:portlocations",
            "PORT_POINT",
            "country='PL'",
            3,
            emodnet_ha::GeometryKind::Point,
        ),
    ];
    assert_eq!(emodnet_ha::LAYERS.len(), expected.len());
    for (layer, (dataset, type_name, feature_type, cql, minimum, kind)) in
        emodnet_ha::LAYERS.iter().zip(expected)
    {
        assert_eq!(layer.dataset, dataset);
        assert_eq!(layer.type_name, type_name);
        assert_eq!(layer.feature_type, feature_type);
        assert_eq!(layer.cql_filter, cql);
        assert_eq!(layer.min_features, minimum);
        assert_eq!(layer.geometry, kind);
    }
}

#[test]
fn layer_urls_request_count_100_srs_4326_and_the_layer_country_filter() {
    for layer in emodnet_ha::LAYERS {
        let url =
            emodnet_ha::layer_url(emodnet_ha::DEFAULT_ENDPOINT, layer).expect("valid endpoint");
        let url = reqwest::Url::parse(&url).unwrap();
        let params: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/wfs");
        assert_eq!(params["service"], "WFS");
        assert_eq!(params["version"], "2.0.0");
        assert_eq!(params["request"], "GetFeature");
        assert_eq!(params["typeName"], layer.type_name);
        assert_eq!(params["outputFormat"], "application/json");
        assert_eq!(params["srsName"], "EPSG:4326");
        assert_eq!(params["count"], "100");
        assert_eq!(params["startIndex"], "0");
        assert_eq!(params["CQL_FILTER"], layer.cql_filter);
        assert!(
            !params.contains_key("bbox"),
            "the HA layers are filtered by country, not bbox"
        );
    }
}

#[test]
fn windfarm_points_fixture_parses_all_twenty_six_points_with_factual_attributes() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_ha_windfarms.json"));
    assert_eq!(collection.number_matched, 26);
    let parsed = emodnet_ha::parse_features(layer("windfarms"), &collection.features);
    assert!(parsed.skipped.is_empty(), "skips: {:?}", parsed.skipped);
    assert_eq!(parsed.features.len(), 26);

    let first = &parsed.features[0];
    assert_eq!(first.dataset, "windfarms");
    assert_eq!(first.feature_type, "WIND_FARM_POINT");
    assert_eq!(first.external_id, "windfarms:windfarms.268");
    assert_eq!(first.name.as_deref(), Some("Baltic Power"));
    assert_eq!(first.status.as_deref(), Some("Construction"));
    assert_eq!(first.country.as_deref(), Some("PL"));
    assert_eq!(first.geometry, point(17.65, 55.05));
    assert_eq!(first.attributes["name"], "Baltic Power");
    assert_eq!(first.attributes["status"], "Construction");
    assert_eq!(first.attributes["power_mw"], 1140.0);
    assert_eq!(first.attributes["n_turbines"], 76);
    assert_eq!(first.attributes["year"], "2026");
    assert_eq!(first.attributes["dist_coast"], 28426.9069649);
    assert!(
        first.attributes.get("notes").is_none(),
        "notes must never be stored"
    );
    assert!(
        first.attributes.get("type_inst").is_none(),
        "only the documented factual keys are stored"
    );
    assert!(
        first.attributes.get("updateyear").is_none(),
        "the catalog update year is not a project fact"
    );

    let planned = parsed
        .features
        .iter()
        .find(|feature| feature.external_id == "windfarms:windfarms.269")
        .expect("Baltica 1 is present");
    assert_eq!(planned.name.as_deref(), Some("Baltica 1"));
    assert_eq!(planned.geometry, point(17.53, 55.56));
    assert!(
        planned.attributes.get("n_turbines").is_none(),
        "a null turbine count is not stored"
    );

    let json = serde_json::to_string(
        &parsed
            .features
            .iter()
            .map(|feature| &feature.attributes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(!json.contains("notes"), "no notes key reaches attributes");
}

#[test]
fn windfarm_polygons_fixture_parses_seven_areas() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_ha_windfarmspoly.json"));
    assert_eq!(collection.number_matched, 7);
    let parsed = emodnet_ha::parse_features(layer("windfarmspoly"), &collection.features);
    assert!(parsed.skipped.is_empty(), "skips: {:?}", parsed.skipped);
    assert_eq!(parsed.features.len(), 7);

    let first = &parsed.features[0];
    assert_eq!(first.dataset, "windfarmspoly");
    assert_eq!(first.feature_type, "WIND_FARM_AREA");
    assert_eq!(first.external_id, "windfarmspoly:windfarmspoly.368");
    assert_eq!(first.name.as_deref(), Some("PZP_43 (Baltex 2)"));
    assert_eq!(first.status.as_deref(), Some("Planned"));
    assert_eq!(first.geometry["type"], "MultiPolygon");
    assert_eq!(first.attributes["area_sqkm"], 118.382820648);
    assert_eq!(first.attributes["power_mw"], 560.0);
    assert!(first.attributes.get("n_turbines").is_none());
    assert!(first.attributes.get("year").is_none());
}

#[test]
fn pipeline_fixture_parses_seventeen_multilines_without_free_text() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_ha_pipelines.json"));
    assert_eq!(collection.number_matched, 17);
    let parsed = emodnet_ha::parse_features(layer("pipelines"), &collection.features);
    assert!(parsed.skipped.is_empty(), "skips: {:?}", parsed.skipped);
    assert_eq!(parsed.features.len(), 17);

    let first = &parsed.features[0];
    assert_eq!(first.dataset, "pipelines");
    assert_eq!(first.feature_type, "PIPELINE");
    assert_eq!(first.external_id, "pipelines:pipelines.614");
    assert_eq!(first.name, None, "the sampled pipelines have no name");
    assert_eq!(first.status.as_deref(), Some("Active"));
    assert_eq!(first.geometry["type"], "MultiLineString");
    assert_eq!(first.attributes["status"], "Active");
    assert_eq!(first.attributes["length_m"], 102.419998169);
    assert_eq!(first.attributes["year"], "2006");
    for key in [
        "notes", "operator", "medium", "size_in", "from_loc", "to_loc",
    ] {
        assert!(
            first.attributes.get(key).is_none(),
            "{key} is not part of the factual attribute allowlist"
        );
    }
    let json = serde_json::to_string(
        &parsed
            .features
            .iter()
            .map(|feature| &feature.attributes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        !json.contains("Maritime Officer"),
        "the CC BY-NC-SA-style notes free text is never stored"
    );
}

#[test]
fn port_fixture_uses_port_id_and_never_originator_fields() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_ha_ports.json"));
    assert_eq!(collection.number_matched, 6);
    let parsed = emodnet_ha::parse_features(layer("portlocations"), &collection.features);
    assert!(parsed.skipped.is_empty(), "skips: {:?}", parsed.skipped);
    assert_eq!(parsed.features.len(), 6);

    let ids: Vec<&str> = parsed
        .features
        .iter()
        .map(|feature| feature.external_id.as_str())
        .collect();
    assert_eq!(ids, ["PLGDN", "PLGDY", "PLHEL", "PLPLC", "PLSWI", "PLSZZ"]);

    let first = &parsed.features[0];
    assert_eq!(first.dataset, "portlocations");
    assert_eq!(first.feature_type, "PORT_POINT");
    assert_eq!(first.name.as_deref(), Some("Gdańsk"));
    assert_eq!(first.country.as_deref(), Some("PL"));
    assert_eq!(first.geometry["type"], "Point");
    assert_eq!(
        first.attributes,
        json!({}),
        "port names go in the name column; originator/GISCO metadata is not stored"
    );
}

#[test]
fn non_polish_features_are_skipped_even_if_the_wfs_returns_them() {
    let features = vec![
        feature(
            Some("windfarms.germany"),
            json!({"country": "Germany", "name": "German project"}),
            point(13.5, 54.5),
        ),
        feature(
            Some("windfarms.denmark"),
            json!({"country": "Denmark", "name": "Danish project"}),
            point(12.5, 55.0),
        ),
        feature(
            Some("windfarms.country-code"),
            json!({"country": "DE", "name": "German code"}),
            point(13.0, 54.0),
        ),
        feature(
            Some("windfarms.country-co"),
            json!({
                "country": "Germany",
                "country_co": "PL",
                "name": "Polish country coordinate",
            }),
            point(18.0, 55.0),
        ),
        feature(
            Some("windfarms.valid"),
            json!({"country": "Poland", "name": "Polish project"}),
            point(18.5, 55.0),
        ),
        feature(
            Some("windfarms.lower"),
            json!({"country": " poland ", "name": "Lowercase project"}),
            point(18.6, 55.0),
        ),
    ];
    let parsed = emodnet_ha::parse_features(layer("windfarms"), &features);
    let ids: Vec<&str> = parsed
        .features
        .iter()
        .map(|feature| feature.external_id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "windfarms:windfarms.country-co",
            "windfarms:windfarms.valid",
            "windfarms:windfarms.lower",
        ],
        "only Poland/PL (or country_co='PL') rows are accepted"
    );
    assert_eq!(parsed.skipped.len(), 3);
    for skip in &parsed.skipped {
        assert!(
            skip.reason.contains("not Poland/PL"),
            "unexpected reason: {}",
            skip.reason
        );
    }
}

#[test]
fn missing_ids_fall_back_to_name_and_a_rounded_centroid() {
    let mut row: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_ha_windfarms.json")).unwrap();
    row["features"][0].as_object_mut().unwrap().remove("id");

    let parse = |row: &Value| {
        let collection: wfs::FeatureCollection = serde_json::from_value(row.clone()).unwrap();
        emodnet_ha::parse_features(layer("windfarms"), &collection.features)
            .features
            .remove(0)
            .external_id
    };

    let first = parse(&row);
    assert_eq!(first, "windfarms:Baltic Power:17.65000,55.05000");
    assert_eq!(first, parse(&row), "the fallback is deterministic");

    row["features"][0]["geometry"]["coordinates"][0] = json!(18.9);
    assert_ne!(first, parse(&row), "a moved feature changes the id");

    // The same name at a different location must not collapse to one row.
    let moved_fixture = {
        let mut row: Value =
            serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_ha_windfarms.json"))
                .unwrap();
        row["features"][0].as_object_mut().unwrap().remove("id");
        row["features"][1]["properties"]["name"] = json!("Baltic Power");
        row["features"][1].as_object_mut().unwrap().remove("id");
        row
    };
    let collection: wfs::FeatureCollection = serde_json::from_value(moved_fixture).unwrap();
    let parsed = emodnet_ha::parse_features(layer("windfarms"), &collection.features);
    assert_ne!(
        parsed.features[0].external_id, parsed.features[1].external_id,
        "name plus rounded centroid keeps same-named projects distinct"
    );

    let unnamed = feature(None, json!({"country": "Poland"}), point(18.0, 55.0));
    let parsed = emodnet_ha::parse_features(layer("windfarms"), &[unnamed]);
    assert_eq!(
        parsed.features[0].external_id,
        "windfarms:unnamed:18.00000,55.00000"
    );

    // Pipelines keep the documented name + length_m + geometry hash fallback.
    let mut pipeline: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_ha_pipelines.json")).unwrap();
    pipeline["features"][0]
        .as_object_mut()
        .unwrap()
        .remove("id");
    let parse_pipeline = |row: &Value| {
        let collection: wfs::FeatureCollection = serde_json::from_value(row.clone()).unwrap();
        emodnet_ha::parse_features(layer("pipelines"), &collection.features)
            .features
            .remove(0)
            .external_id
    };
    let pipeline_id = parse_pipeline(&pipeline);
    assert_eq!(pipeline_id, parse_pipeline(&pipeline), "deterministic");
    let rest = pipeline_id
        .strip_prefix("pipelines:unnamed:")
        .expect("the fallback starts with the layer and name");
    let (length, hash) = rest.split_once(':').unwrap();
    assert_eq!(length.parse::<f64>().unwrap(), 102.419998169);
    assert_eq!(hash.len(), 64);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    pipeline["features"][0]["geometry"]["coordinates"][0][0][0] = json!(18.9);
    assert_ne!(
        pipeline_id,
        parse_pipeline(&pipeline),
        "a moved pipeline changes the hash"
    );

    // A port prefers port_id, then the GeoServer feature id, then name plus
    // rounded centroid.
    let mut port: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_ha_ports.json")).unwrap();
    port["features"][0]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("port_id");
    let collection: wfs::FeatureCollection = serde_json::from_value(port.clone()).unwrap();
    let parsed = emodnet_ha::parse_features(layer("portlocations"), &collection.features);
    assert_eq!(
        parsed.features[0].external_id,
        "portlocations:portlocations.773"
    );

    port["features"][0].as_object_mut().unwrap().remove("id");
    let collection: wfs::FeatureCollection = serde_json::from_value(port).unwrap();
    let parsed = emodnet_ha::parse_features(layer("portlocations"), &collection.features);
    assert_eq!(
        parsed.features[0].external_id,
        "portlocations:Gdańsk:18.65833,54.37390"
    );
}

#[test]
fn null_empty_non_target_and_out_of_envelope_geometry_is_skipped() {
    let windfarms = vec![
        feature(
            None,
            json!({"country": "Poland", "name": "null"}),
            Value::Null,
        ),
        feature(
            Some("windfarms.polygon"),
            json!({"country": "Poland", "name": "wrong type"}),
            json!({
                "type": "Polygon",
                "coordinates": [[[18.0, 55.0], [18.1, 55.0], [18.1, 55.1],
                                  [18.0, 55.0]]],
            }),
        ),
        feature(
            Some("windfarms.projected"),
            json!({"country": "Poland", "name": "projected"}),
            point(500_000.0, 700_000.0),
        ),
        feature(
            Some("windfarms.outside"),
            json!({"country": "Poland", "name": "outside"}),
            point(5.0, 45.0),
        ),
        feature(
            Some("windfarms.empty"),
            json!({"country": "Poland", "name": "empty"}),
            json!({"type": "Point", "coordinates": []}),
        ),
        feature(
            Some("windfarms.valid"),
            json!({"country": "Poland", "name": "valid"}),
            point(18.0, 55.0),
        ),
        feature(
            Some("windfarms.3d"),
            json!({"country": "Poland", "name": "valid 3d"}),
            json!({"type": "Point", "coordinates": [18.5, 55.5, 4.0]}),
        ),
    ];
    let parsed = emodnet_ha::parse_features(layer("windfarms"), &windfarms);
    assert_eq!(parsed.features.len(), 2);
    assert_eq!(parsed.features[0].external_id, "windfarms:windfarms.valid");
    assert_eq!(parsed.features[1].external_id, "windfarms:windfarms.3d");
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
            .any(|skip| skip.reason.contains("not a Point")),
        "a polygon is not accepted for the point layer: {:?}",
        parsed.skipped
    );

    let pipelines = vec![
        feature(
            Some("pipelines.point"),
            json!({"country": "Poland"}),
            point(18.0, 55.0),
        ),
        feature(
            Some("pipelines.short"),
            json!({"country": "Poland"}),
            json!({"type": "LineString", "coordinates": [[18.0, 55.0]]}),
        ),
        feature(
            Some("pipelines.empty"),
            json!({"country": "Poland"}),
            json!({"type": "MultiLineString", "coordinates": []}),
        ),
        feature(
            Some("pipelines.line"),
            json!({"country": "Poland", "length_m": 10.0}),
            json!({"type": "LineString", "coordinates": [[18.0, 55.0], [18.1, 55.1]]}),
        ),
    ];
    let parsed = emodnet_ha::parse_features(layer("pipelines"), &pipelines);
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(parsed.features[0].external_id, "pipelines:pipelines.line");
    assert_eq!(parsed.skipped.len(), 3);

    let polygons = vec![
        feature(
            Some("windfarmspoly.empty"),
            json!({"country": "Poland"}),
            json!({"type": "MultiPolygon", "coordinates": []}),
        ),
        feature(
            Some("windfarmspoly.short-ring"),
            json!({"country": "Poland"}),
            json!({
                "type": "Polygon",
                "coordinates": [[[18.0, 55.0], [18.1, 55.0], [18.0, 55.0]]],
            }),
        ),
        feature(
            Some("windfarmspoly.point"),
            json!({"country": "Poland"}),
            point(18.0, 55.0),
        ),
        feature(
            Some("windfarmspoly.valid"),
            json!({"country": "Poland"}),
            json!({
                "type": "Polygon",
                "coordinates": [[[18.0, 55.0], [18.1, 55.0], [18.1, 55.1],
                                  [18.0, 55.0]]],
            }),
        ),
    ];
    let parsed = emodnet_ha::parse_features(layer("windfarmspoly"), &polygons);
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(
        parsed.features[0].external_id,
        "windfarmspoly:windfarmspoly.valid"
    );
    assert_eq!(parsed.skipped.len(), 3);
}

#[test]
fn endpoint_validation_requires_the_canonical_host() {
    assert!(
        emodnet_ha::validate_endpoint("https://ows.emodnet-humanactivities.eu/wfs").is_ok(),
        "the canonical WFS host is allowed"
    );
    assert!(
        emodnet_ha::validate_endpoint("http://127.0.0.1:8080/wfs").is_ok(),
        "loopback endpoints are allowed for offline tests"
    );

    let error = emodnet_ha::validate_endpoint("https://example.com/wfs")
        .expect_err("only the EMODnet Human Activities host is allowed");
    assert!(
        error.to_string().contains("ows.emodnet-humanactivities.eu"),
        "unexpected error: {error}"
    );

    let error = emodnet_ha::validate_endpoint("http://ows.emodnet-humanactivities.eu/wfs")
        .expect_err("the production host must use HTTPS");
    assert!(
        error.to_string().contains("https"),
        "unexpected error: {error}"
    );
}
