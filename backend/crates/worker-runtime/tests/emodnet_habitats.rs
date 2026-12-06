//! Offline EMODnet Seabed Habitats parser tests. No network and no database.

use serde_json::{Value, json};
use worker_runtime::sources::{emodnet_habitats, wfs};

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

fn polygon() -> Value {
    json!({
        "type": "MultiPolygon",
        "coordinates": [[[[18.0, 55.0], [18.2, 55.0], [18.2, 55.2],
                          [18.0, 55.2], [18.0, 55.0]]]],
    })
}

#[test]
fn layer_metadata_uses_euseamap_2025_eunis_2019_and_never_helcom() {
    assert_eq!(emodnet_habitats::SOURCE, "EMODNET_HABITATS");
    assert_eq!(emodnet_habitats::DATASET_VERSION, "EUSeaMap_2025");
    assert_eq!(
        emodnet_habitats::LAYER,
        "emodnet_view:eusm2025_eunis2019_800"
    );
    assert!(
        !emodnet_habitats::LAYER.contains("helcom"),
        "the HELCOM layer returned null geometry and must never be requested"
    );
    assert_eq!(
        emodnet_habitats::DEFAULT_ENDPOINT,
        "https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs"
    );
    assert_eq!(emodnet_habitats::BBOX, "14.2,53.8,19.0,54.9,EPSG:4326");
    assert_eq!(emodnet_habitats::ENVELOPE, (10.0, 53.0, 25.0, 56.5));
    assert_eq!(emodnet_habitats::MIN_FEATURES, 300);
    assert_eq!(emodnet_habitats::CONFIDENCE, "MEDIUM");
    assert_eq!(emodnet_habitats::LICENSE, "CC BY 4.0");
    assert_eq!(
        emodnet_habitats::ATTRIBUTION,
        "Licensed under CC-BY 4.0 from the European Marine Observation and Data \
         Network (EMODnet) Seabed Habitats initiative \
         (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the \
         European Commission."
    );
    assert!(emodnet_habitats::USER_AGENT_VALUE.starts_with("rf-platform-"));
}

#[test]
fn layer_url_requests_the_eunis_bbox_at_count_500() {
    let url = emodnet_habitats::layer_url(
        "https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs",
    )
    .expect("valid endpoint");
    let url = reqwest::Url::parse(&url).unwrap();
    let params: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(url.path(), "/geoserver/emodnet_view/wfs");
    assert_eq!(params["service"], "WFS");
    assert_eq!(params["version"], "2.0.0");
    assert_eq!(params["request"], "GetFeature");
    assert_eq!(params["typeName"], "emodnet_view:eusm2025_eunis2019_800");
    assert_eq!(params["outputFormat"], "application/json");
    assert_eq!(params["srsName"], "EPSG:4326");
    assert_eq!(params["bbox"], "14.2,53.8,19.0,54.9,EPSG:4326");
    assert_eq!(params["count"], "500");
    assert_eq!(params["startIndex"], "0");
    assert!(!params["typeName"].contains("helcom"));
}

#[test]
fn fixture_parses_the_eunis_2019_fields_and_feature_ids() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_habitats.json"));
    assert_eq!(collection.number_matched, 410);
    let parsed = emodnet_habitats::parse_features(&collection.features);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features.len(), 2);

    let first = &parsed.features[0];
    assert_eq!(
        first.external_id,
        "EUSeaMap_2025:eusm2025_eunis2019_800.2765385"
    );
    assert_eq!(first.eunis2019_code.as_deref(), Some("MB33"));
    assert_eq!(
        first.eunis2019_description.as_deref(),
        Some("MB33: Baltic infralittoral coarse sediment")
    );
    assert_eq!(
        first.eunis_level2.as_deref(),
        Some("MB3: Infralittoral coarse sediment")
    );
    assert_eq!(first.substrate.as_deref(), Some("Coarse substrate"));
    assert_eq!(first.biozone.as_deref(), Some("Infralittoral"));
    assert_eq!(first.energy_class.as_deref(), Some("High energy"));
    assert_eq!(first.salinity.as_deref(), Some("Mesohaline"));
    assert_eq!(first.oxygen, None, "a whitespace-only value is not stored");
    assert_eq!(first.msfd_bbht, None);
    assert_eq!(first.geometry["type"], "MultiPolygon");

    let second = &parsed.features[1];
    assert_eq!(
        second.external_id,
        "EUSeaMap_2025:eusm2025_eunis2019_800.2765550"
    );
    assert_eq!(second.eunis2019_code.as_deref(), Some("MC33"));
    assert_eq!(second.biozone.as_deref(), Some("Shallow circalittoral"));
    assert_eq!(
        second.eunis_level2.as_deref(),
        Some("MC3: Circalittoral coarse sediment")
    );
    assert_eq!(second.oxygen, None);
}

#[test]
fn optional_text_fields_are_trimmed_and_msfd_is_mapped_when_present() {
    let features = vec![feature(
        Some("eusm2025_eunis2019_800.1"),
        json!({
            "eunis2019c": "  MB33  ",
            "eunis2019d": "",
            "all2019dl2": "   ",
            "substrate": "Coarse substrate",
            "biozone": null,
            "energy": " ",
            "salinity": "Mesohaline",
            "oxygen": null,
            "msfd_bbht": "Circalittoral rock and biogenic reef",
        }),
        polygon(),
    )];
    let parsed = emodnet_habitats::parse_features(&features);
    assert!(parsed.skipped.is_empty());
    let habitat = &parsed.features[0];
    assert_eq!(habitat.eunis2019_code.as_deref(), Some("MB33"));
    assert_eq!(habitat.eunis2019_description, None);
    assert_eq!(habitat.eunis_level2, None);
    assert_eq!(habitat.substrate.as_deref(), Some("Coarse substrate"));
    assert_eq!(habitat.biozone, None);
    assert_eq!(habitat.energy_class, None);
    assert_eq!(habitat.salinity.as_deref(), Some("Mesohaline"));
    assert_eq!(habitat.oxygen, None);
    assert_eq!(
        habitat.msfd_bbht.as_deref(),
        Some("Circalittoral rock and biogenic reef")
    );
}

#[test]
fn a_feature_without_an_id_falls_back_to_eunis_and_a_stable_hash() {
    let mut row: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/emodnet_habitats.json")).unwrap();
    row["features"][0].as_object_mut().unwrap().remove("id");

    let parse = |row: &Value| {
        let collection: wfs::FeatureCollection = serde_json::from_value(row.clone()).unwrap();
        emodnet_habitats::parse_features(&collection.features)
            .features
            .remove(0)
            .external_id
    };

    let first = parse(&row);
    let prefix = "eunis2019_code:MB33:";
    assert!(first.starts_with(prefix), "unexpected id {first}");
    let hash = &first[prefix.len()..];
    assert_eq!(hash.len(), 64);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first, parse(&row), "the fallback is deterministic");

    row["features"][0]["geometry"]["coordinates"][0][0][0][0] = json!(18.9);
    assert_ne!(first, parse(&row), "a moved polygon changes the id");

    row["features"][0]["properties"]["eunis2019c"] = json!("  ");
    let no_code = parse(&row);
    assert!(
        no_code.starts_with("eunis2019_code:unknown:"),
        "a missing EUNIS code still yields a stable fallback: {no_code}"
    );
}

#[test]
fn a_polygon_is_accepted_for_the_multi_polygon_column() {
    let parsed = emodnet_habitats::parse_features(&[feature(
        Some("eusm2025_eunis2019_800.2"),
        json!({"eunis2019c": "MB33"}),
        json!({
            "type": "Polygon",
            "coordinates": [[[18.0, 55.0], [18.2, 55.0], [18.2, 55.2],
                              [18.0, 55.2], [18.0, 55.0]]],
        }),
    )]);
    assert!(parsed.skipped.is_empty());
    assert_eq!(parsed.features[0].geometry["type"], "Polygon");
}

#[test]
fn null_and_invalid_geometry_is_skipped_with_a_reason() {
    let features = vec![
        feature(
            Some("eusm2025_eunis2019_800.null"),
            json!({"eunis2019c": "MB33"}),
            Value::Null,
        ),
        feature(
            Some("eusm2025_eunis2019_800.point"),
            json!({"eunis2019c": "MB33"}),
            json!({"type": "Point", "coordinates": [18.0, 55.0]}),
        ),
        feature(
            Some("eusm2025_eunis2019_800.projected"),
            json!({"eunis2019c": "MB33"}),
            json!({
                "type": "MultiPolygon",
                "coordinates": [[[[500_000.0, 700_000.0], [500_001.0, 700_000.0],
                                  [500_001.0, 700_001.0], [500_000.0, 700_000.0]]]],
            }),
        ),
        feature(
            Some("eusm2025_eunis2019_800.outside"),
            json!({"eunis2019c": "MB33"}),
            json!({
                "type": "MultiPolygon",
                "coordinates": [[[[5.0, 45.0], [5.2, 45.0], [5.2, 45.2],
                                  [5.0, 45.0]]]],
            }),
        ),
        feature(
            Some("eusm2025_eunis2019_800.empty"),
            json!({"eunis2019c": "MB33"}),
            json!({"type": "MultiPolygon", "coordinates": []}),
        ),
        feature(
            Some("eusm2025_eunis2019_800.3d"),
            json!({"eunis2019c": "MB33"}),
            json!({
                "type": "MultiPolygon",
                "coordinates": [[[[18.0, 55.0, 4.0], [18.2, 55.0, 4.0],
                                  [18.2, 55.2, 4.0], [18.0, 55.0, 4.0]]]],
            }),
        ),
    ];
    let parsed = emodnet_habitats::parse_features(&features);
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(
        parsed.features[0].external_id,
        "EUSeaMap_2025:eusm2025_eunis2019_800.3d"
    );
    assert_eq!(parsed.skipped.len(), 5);
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("null")),
        "null geometry is skipped with a reason: {:?}",
        parsed.skipped
    );
    assert!(
        parsed
            .skipped
            .iter()
            .any(|skip| skip.reason.contains("outside")),
        "projected/out-of-envelope coordinates are rejected: {:?}",
        parsed.skipped
    );
}

#[test]
fn the_null_helcom_fixture_yields_no_usable_habitats() {
    let collection = page(include_bytes!("fixtures/c12/emodnet_habitats_null.json"));
    let parsed = emodnet_habitats::parse_features(&collection.features);
    assert!(parsed.features.is_empty());
    assert_eq!(parsed.skipped.len(), 1);
    assert!(
        parsed.skipped[0].reason.contains("geometry"),
        "unexpected reason: {}",
        parsed.skipped[0].reason
    );
}

#[test]
fn endpoint_validation_requires_the_canonical_host() {
    assert!(
        emodnet_habitats::validate_endpoint(
            "https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs"
        )
        .is_ok(),
        "the canonical WFS host is allowed"
    );
    assert!(
        emodnet_habitats::validate_endpoint("http://127.0.0.1:8080/wfs").is_ok(),
        "loopback endpoints are allowed for offline tests"
    );

    let error = emodnet_habitats::validate_endpoint("https://example.com/wfs")
        .expect_err("only the EMODnet seabed-habitats host is allowed");
    assert!(
        error.to_string().contains("ows.emodnet-seabedhabitats.eu"),
        "unexpected error: {error}"
    );

    let error = emodnet_habitats::validate_endpoint("http://ows.emodnet-seabedhabitats.eu/wfs")
        .expect_err("the production host must use HTTPS");
    assert!(
        error.to_string().contains("https"),
        "unexpected error: {error}"
    );
}
