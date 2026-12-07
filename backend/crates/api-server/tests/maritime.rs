//! Phase C12a maritime JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test maritime -- --ignored`
//!
//! Every route is authenticated and current-only. The tests cover source
//! gates, filters/bbox/pagination, geometry/provenance, the bathymetry
//! not-for-navigation metadata, the SIPAM NC-SA free-text exclusion, and the
//! read-only guarantee for the UKE/C11/C8a tables. No live network is used.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;
use worker_runtime::sources::{emodnet_bathymetry, emodnet_ha, emodnet_habitats, sipam};

use common::maritime::{self, FOREIGN_SENTINEL, NC_SA_SENTINEL, RAW_SENTINEL};
use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.230";
const IP_ZONES: &str = "198.51.100.231";
const IP_PORTS: &str = "198.51.100.232";
const IP_FEATURES: &str = "198.51.100.233";
const IP_BATHY: &str = "198.51.100.234";
const IP_HABITATS: &str = "198.51.100.235";
const IP_ACTIVITIES: &str = "198.51.100.236";
const IP_GATES: &str = "198.51.100.237";
const IP_WRITES: &str = "198.51.100.238";
const IP_PARTIAL: &str = "198.51.100.244";

const ZONES: &str = "/api/v1/maritime/zones";
const PORTS: &str = "/api/v1/maritime/ports";
const FEATURES: &str = "/api/v1/maritime/features";
const BATHYMETRY: &str = "/api/v1/maritime/bathymetry";
const HABITATS: &str = "/api/v1/maritime/habitats";
const ACTIVITIES: &str = "/api/v1/maritime/human-activities";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn item<'a>(body: &'a Value, key: &str, value: &str) -> &'a Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("missing item with {key}={value}: {body}"))
}

fn external_ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| {
            item["external_id"]
                .as_str()
                .expect("external_id")
                .to_string()
        })
        .collect()
}

fn assert_bbox(value: &Value) {
    let bbox = value.as_array().expect("bbox array");
    assert_eq!(bbox.len(), 4, "bbox has four coordinates: {value}");
    for coordinate in bbox {
        assert!(coordinate.as_f64().is_some(), "bbox coordinate is numeric");
    }
}

fn assert_geometry(value: &Value, expected_type: &str) {
    assert_eq!(
        value["type"].as_str(),
        Some(expected_type),
        "geometry type: {value}"
    );
    assert!(
        value["coordinates"].is_array(),
        "geometry coordinates are present"
    );
}

fn assert_no_sentinels(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for sentinel in [NC_SA_SENTINEL, RAW_SENTINEL, FOREIGN_SENTINEL] {
        assert!(
            !serialized.contains(sentinel),
            "sentinel {sentinel} must never reach an API response: {serialized}"
        );
    }
}

fn assert_provenance(item: &Value, source: &str, license: &str, attribution: &str) {
    assert_eq!(item["source"], source);
    assert_eq!(item["license"], license);
    assert_eq!(item["attribution"], attribution);
    assert!(
        item["source_url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http")),
        "source_url is present"
    );
    assert!(
        item["fetched_at"].as_str().is_some(),
        "fetched_at is present"
    );
    assert!(
        item["confidence"].as_str().is_some(),
        "confidence is present"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [ZONES, PORTS, FEATURES, BATHYMETRY, HABITATS, ACTIVITIES] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_zones_filter_by_type_bbox_and_reject_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ZONES,
        "maritime-zone-admin",
        "maritime zone password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, ZONES, &jar, IP_ZONES).await;
    assert_no_sentinels(&all);
    assert_eq!(all["total"], fixtures.zone_rows);
    assert_eq!(all["limit"], 50);
    assert_eq!(all["offset"], 0);
    assert_eq!(
        all["items"].as_array().expect("items").len(),
        fixtures.zone_rows as usize
    );

    for zone in all["items"].as_array().expect("items") {
        assert_provenance(zone, "SIPAM", sipam::LICENSE, sipam::ATTRIBUTION);
        assert!(zone["dataset"].as_str().is_some());
        assert_bbox(&zone["bbox"]);
        assert!(zone["geometry"]["type"].as_str().is_some());
    }

    let eez = item(&all, "feature_type", "EEZ");
    assert_eq!(eez["name"], "Polska Wyłączna Strefa Ekonomiczna");
    assert_eq!(eez["properties"]["eez_id"], "mgm.eez.0000001");
    assert_geometry(&eez["geometry"], "MultiPolygon");

    for (value, expected_type) in [
        ("eez", "EEZ"),
        ("territorial_sea", "TERRITORIAL_SEA"),
        ("contiguous_zone", "CONTIGUOUS_ZONE"),
        ("baseline", "BASELINE"),
        ("coastline", "COASTLINE"),
    ] {
        let filtered = get_json(&app, &format!("{ZONES}?type={value}"), &jar, IP_ZONES).await;
        assert_eq!(filtered["total"], 1, "type={value}");
        assert_eq!(filtered["items"][0]["feature_type"], expected_type);
    }

    let invalid = get(
        &app,
        &format!("{ZONES}?type=investment_permit"),
        &jar,
        IP_ZONES,
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let bbox = get_json(
        &app,
        &format!("{ZONES}?bbox=18.55,54.95,18.95,55.15"),
        &jar,
        IP_ZONES,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(bbox["items"][0]["feature_type"], "EEZ");

    let empty = get_json(&app, &format!("{ZONES}?bbox=0,0,1,1"), &jar, IP_ZONES).await;
    assert_eq!(empty["total"], 0);

    let invalid_bbox = get(&app, &format!("{ZONES}?bbox=1,2,3"), &jar, IP_ZONES).await;
    assert_eq!(invalid_bbox.status(), StatusCode::BAD_REQUEST);

    let as_of = get(&app, &format!("{ZONES}?as_of=2026-01-01"), &jar, IP_ZONES).await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let first = get_json(&app, &format!("{ZONES}?limit=2"), &jar, IP_ZONES).await;
    let again = get_json(&app, &format!("{ZONES}?limit=2"), &jar, IP_ZONES).await;
    assert_eq!(first, again, "the zone page order is stable");
    assert_eq!(first["total"], fixtures.zone_rows);
    assert_eq!(first["limit"], 2);
    assert_eq!(first["offset"], 0);

    let second = get_json(&app, &format!("{ZONES}?limit=2&offset=2"), &jar, IP_ZONES).await;
    assert_eq!(second["total"], fixtures.zone_rows);
    assert_eq!(second["offset"], 2);
    assert_eq!(second["items"].as_array().expect("items").len(), 2);
    for external_id in external_ids(&first) {
        assert!(
            !external_ids(&second).contains(&external_id),
            "consecutive pages do not repeat rows"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_ports_filter_by_type_search_and_bbox(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PORTS,
        "maritime-port-admin",
        "maritime port password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, PORTS, &jar, IP_PORTS).await;
    assert_no_sentinels(&all);
    assert_eq!(all["total"], fixtures.port_rows);
    assert_eq!(all["items"].as_array().expect("items").len(), 3);

    let port = item(&all, "feature_type", "PORT");
    assert_provenance(port, "SIPAM", sipam::LICENSE, sipam::ATTRIBUTION);
    assert_eq!(port["name"], "Port Morski w Gdańsku");
    assert_eq!(port["name_short"], "Port Gdańsk");
    assert_eq!(port["status"], "legal_force");
    assert_eq!(port["external_id"], "port-test-1");
    assert_geometry(&port["geometry"], "MultiPolygon");
    assert_bbox(&port["bbox"]);

    for (value, expected_type) in [
        ("port", "PORT"),
        ("roadstead", "ROADSTEAD"),
        ("marina", "MARINA"),
    ] {
        let filtered = get_json(&app, &format!("{PORTS}?type={value}"), &jar, IP_PORTS).await;
        assert_eq!(filtered["total"], 1, "type={value}");
        assert_eq!(filtered["items"][0]["feature_type"], expected_type);
    }

    let invalid = get(&app, &format!("{PORTS}?type=terminal"), &jar, IP_PORTS).await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let search = get_json(&app, &format!("{PORTS}?q=Reda"), &jar, IP_PORTS).await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["feature_type"], "ROADSTEAD");

    let external_id_search =
        get_json(&app, &format!("{PORTS}?q=marina-test"), &jar, IP_PORTS).await;
    assert_eq!(external_id_search["total"], 1);
    assert_eq!(external_id_search["items"][0]["feature_type"], "MARINA");

    let bbox = get_json(
        &app,
        &format!("{PORTS}?bbox=18.60,54.30,18.70,54.42"),
        &jar,
        IP_PORTS,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(bbox["items"][0]["feature_type"], "PORT");

    let as_of = get(&app, &format!("{PORTS}?as_of=2026-01-01"), &jar, IP_PORTS).await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let first = get_json(&app, &format!("{PORTS}?limit=1"), &jar, IP_PORTS).await;
    let second = get_json(&app, &format!("{PORTS}?limit=1&offset=1"), &jar, IP_PORTS).await;
    assert_eq!(first["total"], fixtures.port_rows);
    assert_eq!(second["total"], fixtures.port_rows);
    assert_ne!(external_ids(&first), external_ids(&second));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_features_filter_by_type_status_search_bbox_and_hide_nc_sa(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FEATURES,
        "maritime-feature-admin",
        "maritime feature password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, FEATURES, &jar, IP_FEATURES).await;
    assert_no_sentinels(&all);
    assert_eq!(
        all["total"], fixtures.feature_rows,
        "the retired and foreign rows stay hidden"
    );
    assert_eq!(all["items"].as_array().expect("items").len(), 7);

    let wreck = item(&all, "feature_type", "WRECK");
    assert_provenance(wreck, "SIPAM", sipam::LICENSE, sipam::ATTRIBUTION);
    assert_eq!(wreck["name"], "BROK");
    assert_eq!(wreck["name_short"], "BRK");
    assert_eq!(wreck["properties"]["wreck_id"], "mgm.wre.0000260");
    assert_eq!(wreck["properties"]["depth_m"], 12.5);
    assert_eq!(wreck["properties"]["length"], 45);
    assert_eq!(wreck["properties"]["width"], 12);
    assert_eq!(wreck["properties"]["height"], 8);
    for forbidden in [
        "description",
        "comments",
        "notes",
        "additional_description",
        "raw",
    ] {
        assert!(
            wreck["properties"].get(forbidden).is_none(),
            "the {forbidden} key must be stripped from properties"
        );
    }
    assert_geometry(&wreck["geometry"], "Point");
    assert_bbox(&wreck["bbox"]);

    for (value, expected_type) in [
        ("wreck", "WRECK"),
        ("restricted_zone", "RESTRICTED_ZONE"),
        ("traffic_route", "TRAFFIC_ROUTE"),
        ("cable_pipeline", "CABLE_PIPELINE"),
        ("safety_zone", "SAFETY_ZONE"),
        ("wind_farm", "WIND_FARM"),
        ("investment_permit", "INVESTMENT_PERMIT"),
    ] {
        let filtered = get_json(&app, &format!("{FEATURES}?type={value}"), &jar, IP_FEATURES).await;
        assert_eq!(filtered["total"], 1, "type={value}");
        assert_eq!(filtered["items"][0]["feature_type"], expected_type);
    }

    let invalid = get(&app, &format!("{FEATURES}?type=port"), &jar, IP_FEATURES).await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let legal = get_json(
        &app,
        &format!("{FEATURES}?status=legal_force"),
        &jar,
        IP_FEATURES,
    )
    .await;
    assert_eq!(legal["total"], 2);
    for item in legal["items"].as_array().expect("items") {
        assert_eq!(item["status"], "legal_force");
    }

    let search = get_json(&app, &format!("{FEATURES}?q=BRK"), &jar, IP_FEATURES).await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["external_id"], "wreck-test-1");

    let bbox = get_json(
        &app,
        &format!("{FEATURES}?bbox=18.54,54.58,18.57,54.63"),
        &jar,
        IP_FEATURES,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(bbox["items"][0]["feature_type"], "WRECK");

    let as_of = get(
        &app,
        &format!("{FEATURES}?as_of=2026-01-01"),
        &jar,
        IP_FEATURES,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let first = get_json(&app, &format!("{FEATURES}?limit=3"), &jar, IP_FEATURES).await;
    let second = get_json(
        &app,
        &format!("{FEATURES}?limit=3&offset=3"),
        &jar,
        IP_FEATURES,
    )
    .await;
    assert_eq!(first["total"], fixtures.feature_rows);
    assert_eq!(second["total"], fixtures.feature_rows);
    for external_id in external_ids(&first) {
        assert!(!external_ids(&second).contains(&external_id));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_bathymetry_filters_and_reports_not_for_navigation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BATHY,
        "maritime-bathy-admin",
        "maritime bathy password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, BATHYMETRY, &jar, IP_BATHY).await;
    assert_no_sentinels(&all);
    assert_eq!(all["total"], fixtures.contour_rows);
    assert_eq!(all["not_for_navigation"], true);
    assert!(
        all["notice"]
            .as_str()
            .is_some_and(|notice| notice.contains("not for navigation")),
        "the bathymetry response carries the navigation warning: {all}"
    );

    for contour in all["items"].as_array().expect("items") {
        assert_eq!(contour["source"], "EMODNET_BATHY");
        assert_eq!(contour["dataset"], emodnet_bathymetry::DATASET_VERSION);
        assert_eq!(contour["license"], emodnet_bathymetry::LICENSE);
        assert_eq!(contour["attribution"], emodnet_bathymetry::ATTRIBUTION);
        assert!(contour["elevation_m"].as_i64().is_some());
        assert_geometry(&contour["geometry"], "LineString");
        assert_bbox(&contour["bbox"]);
    }

    let elevations: Vec<i64> = all["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|contour| contour["elevation_m"].as_i64().expect("elevation"))
        .collect();
    assert_eq!(elevations, vec![-20, -10, 50]);

    let bbox = get_json(
        &app,
        &format!("{BATHYMETRY}?bbox=15.0,55.0,15.4,55.4"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(bbox["total"], 2);

    let min = get_json(
        &app,
        &format!("{BATHYMETRY}?min_elevation_m=-15"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(min["total"], 2);

    let max = get_json(
        &app,
        &format!("{BATHYMETRY}?max_elevation_m=0"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(max["total"], 2);

    let both = get_json(
        &app,
        &format!("{BATHYMETRY}?min_elevation_m=-15&max_elevation_m=0"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(both["total"], 1);
    assert_eq!(both["items"][0]["elevation_m"], -10);

    let invalid_range = get(
        &app,
        &format!("{BATHYMETRY}?min_elevation_m=10&max_elevation_m=-10"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(invalid_range.status(), StatusCode::BAD_REQUEST);

    let invalid_number = get(
        &app,
        &format!("{BATHYMETRY}?min_elevation_m=deep"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(invalid_number.status(), StatusCode::BAD_REQUEST);

    let as_of = get(
        &app,
        &format!("{BATHYMETRY}?as_of=2026-01-01"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let first = get_json(&app, &format!("{BATHYMETRY}?limit=1"), &jar, IP_BATHY).await;
    let second = get_json(
        &app,
        &format!("{BATHYMETRY}?limit=1&offset=1"),
        &jar,
        IP_BATHY,
    )
    .await;
    assert_eq!(first["total"], fixtures.contour_rows);
    assert_eq!(second["total"], fixtures.contour_rows);
    assert_ne!(
        first["items"][0]["external_id"],
        second["items"][0]["external_id"]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_habitats_filter_by_eunis_substrate_biozone_and_bbox(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HABITATS,
        "maritime-habitat-admin",
        "maritime habitat password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, HABITATS, &jar, IP_HABITATS).await;
    assert_no_sentinels(&all);
    assert_eq!(all["total"], fixtures.habitat_rows);
    assert_eq!(all["items"].as_array().expect("items").len(), 2);

    let mb33 = item(&all, "eunis2019_code", "MB33");
    assert_provenance(
        mb33,
        "EMODNET_HABITATS",
        emodnet_habitats::LICENSE,
        emodnet_habitats::ATTRIBUTION,
    );
    assert_eq!(mb33["dataset"], emodnet_habitats::DATASET_VERSION);
    assert_eq!(mb33["eunis_level2"], "MB3: Infralittoral coarse sediment");
    assert_eq!(mb33["substrate"], "Coarse substrate");
    assert_eq!(mb33["biozone"], "Infralittoral");
    assert_eq!(mb33["energy_class"], "Moderate");
    assert_eq!(mb33["salinity"], "Euhaline");
    assert_eq!(mb33["oxygen"], "Well oxygenated");
    assert_eq!(mb33["msfd_bbht"], "MB6");
    assert_geometry(&mb33["geometry"], "MultiPolygon");
    assert_bbox(&mb33["bbox"]);

    let eunis = get_json(
        &app,
        &format!("{HABITATS}?eunis2019=MB33"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(eunis["total"], 1);
    assert_eq!(eunis["items"][0]["eunis2019_code"], "MB33");

    let substrate = get_json(
        &app,
        &format!("{HABITATS}?substrate=Coarse%20substrate"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(substrate["total"], 2);

    let biozone = get_json(
        &app,
        &format!("{HABITATS}?biozone=Infralittoral"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(biozone["total"], 1);
    assert_eq!(biozone["items"][0]["eunis2019_code"], "MB33");

    let combined = get_json(
        &app,
        &format!("{HABITATS}?eunis2019=MB33&substrate=Coarse%20substrate"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(combined["total"], 1);

    let unknown = get_json(
        &app,
        &format!("{HABITATS}?eunis2019=ZZ99"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(unknown["total"], 0);

    let bbox = get_json(
        &app,
        &format!("{HABITATS}?bbox=17.6,54.7,17.9,54.9"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(bbox["items"][0]["eunis2019_code"], "MB33");

    let as_of = get(
        &app,
        &format!("{HABITATS}?as_of=2026-01-01"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let first = get_json(&app, &format!("{HABITATS}?limit=1"), &jar, IP_HABITATS).await;
    let second = get_json(
        &app,
        &format!("{HABITATS}?limit=1&offset=1"),
        &jar,
        IP_HABITATS,
    )
    .await;
    assert_eq!(first["total"], fixtures.habitat_rows);
    assert_eq!(second["total"], fixtures.habitat_rows);
    assert_ne!(
        first["items"][0]["external_id"],
        second["items"][0]["external_id"]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_human_activities_filter_and_isolate_from_sipam(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ACTIVITIES,
        "maritime-activity-admin",
        "maritime activity password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let all = get_json(&app, ACTIVITIES, &jar, IP_ACTIVITIES).await;
    assert_no_sentinels(&all);
    assert_eq!(all["total"], fixtures.activity_rows);
    assert_eq!(all["items"].as_array().expect("items").len(), 4);

    for activity in all["items"].as_array().expect("items") {
        assert_provenance(
            activity,
            "EMODNET_HA",
            emodnet_ha::LICENSE,
            emodnet_ha::ATTRIBUTION,
        );
    }

    let wind = item(&all, "feature_type", "WIND_FARM_POINT");
    assert_eq!(wind["name"], "Baltic Power");
    assert_eq!(wind["status"], "Construction");
    assert_eq!(wind["properties"]["power_mw"], 1140.0);
    assert_eq!(wind["properties"]["n_turbines"], 76);
    assert_geometry(&wind["geometry"], "Point");

    let pipeline = item(&all, "feature_type", "PIPELINE");
    assert!(pipeline["name"].is_null());
    assert_eq!(pipeline["status"], "Active");
    assert_eq!(pipeline["properties"]["length_m"], 102.419998169);
    assert_geometry(&pipeline["geometry"], "MultiLineString");

    let port = item(&all, "feature_type", "PORT_POINT");
    assert_eq!(port["name"], "Gdańsk");
    assert_eq!(port["external_id"], "PLGDN");

    for (value, expected) in [("wind_farm", 2), ("pipeline", 1), ("port", 1)] {
        let filtered = get_json(
            &app,
            &format!("{ACTIVITIES}?type={value}"),
            &jar,
            IP_ACTIVITIES,
        )
        .await;
        assert_eq!(filtered["total"], expected, "type={value}");
    }

    let invalid = get(
        &app,
        &format!("{ACTIVITIES}?type=wreck"),
        &jar,
        IP_ACTIVITIES,
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let search = get_json(&app, &format!("{ACTIVITIES}?q=Baltic"), &jar, IP_ACTIVITIES).await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["name"], "Baltic Power");

    let status = get_json(
        &app,
        &format!("{ACTIVITIES}?status=planned"),
        &jar,
        IP_ACTIVITIES,
    )
    .await;
    assert_eq!(status["total"], 1);
    assert_eq!(status["items"][0]["name"], "PZP_43 (Baltex 2)");

    let bbox = get_json(
        &app,
        &format!("{ACTIVITIES}?bbox=18.50,54.58,18.55,54.65"),
        &jar,
        IP_ACTIVITIES,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(bbox["items"][0]["feature_type"], "PIPELINE");

    let as_of = get(
        &app,
        &format!("{ACTIVITIES}?as_of=2026-01-01"),
        &jar,
        IP_ACTIVITIES,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let serialized = serde_json::to_string(&all).expect("serialize activities");
    assert!(
        !serialized.contains("Morska Farma Wiatrowa"),
        "SIPAM features never appear on the human-activities route"
    );

    let first = get_json(&app, &format!("{ACTIVITIES}?limit=2"), &jar, IP_ACTIVITIES).await;
    let second = get_json(
        &app,
        &format!("{ACTIVITIES}?limit=2&offset=2"),
        &jar,
        IP_ACTIVITIES,
    )
    .await;
    assert_eq!(first["total"], fixtures.activity_rows);
    assert_eq!(second["total"], fixtures.activity_rows);
    for external_id in external_ids(&first) {
        assert!(!external_ids(&second).contains(&external_id));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_source_gates_hide_disabled_pending_and_foreign_sources(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "maritime-gate-admin",
        "maritime gate password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    // The migration contract: the four C12a sources are enabled/approved,
    // EFIS/GFW are disabled/pending.
    let gates: Vec<(String, bool, String)> = sqlx::query_as(
        "SELECT key, enabled, license_status FROM source_catalog
         WHERE key IN ('SIPAM', 'EMODNET_BATHY', 'EMODNET_HABITATS', 'EMODNET_HA',
                       'EFIS', 'GFW')
         ORDER BY key",
    )
    .fetch_all(&state.db)
    .await
    .expect("source gates");
    for (key, enabled, status) in &gates {
        match key.as_str() {
            "EFIS" | "GFW" => {
                assert!(!enabled, "{key} stays disabled");
                assert_eq!(status, "pending", "{key} stays licence-pending");
            }
            _ => {
                assert!(enabled, "{key} is enabled");
                assert_eq!(status, "approved", "{key} is approved");
            }
        }
    }

    maritime::set_source_gate(&state.db, "SIPAM", false, "approved").await;
    assert_eq!(get_json(&app, ZONES, &jar, IP_GATES).await["total"], 0);
    assert_eq!(get_json(&app, PORTS, &jar, IP_GATES).await["total"], 0);
    assert_eq!(get_json(&app, FEATURES, &jar, IP_GATES).await["total"], 0);
    assert_eq!(get_json(&app, ACTIVITIES, &jar, IP_GATES).await["total"], 4);

    maritime::set_source_gate(&state.db, "SIPAM", true, "pending").await;
    assert_eq!(get_json(&app, ZONES, &jar, IP_GATES).await["total"], 0);
    assert_eq!(get_json(&app, FEATURES, &jar, IP_GATES).await["total"], 0);

    maritime::set_source_gate(&state.db, "SIPAM", true, "approved").await;
    assert_eq!(
        get_json(&app, ZONES, &jar, IP_GATES).await["total"],
        fixtures.zone_rows
    );

    maritime::set_source_gate(&state.db, "EMODNET_BATHY", false, "approved").await;
    assert_eq!(get_json(&app, BATHYMETRY, &jar, IP_GATES).await["total"], 0);
    maritime::set_source_gate(&state.db, "EMODNET_BATHY", true, "approved").await;

    maritime::set_source_gate(&state.db, "EMODNET_HABITATS", true, "pending").await;
    assert_eq!(get_json(&app, HABITATS, &jar, IP_GATES).await["total"], 0);
    maritime::set_source_gate(&state.db, "EMODNET_HABITATS", true, "approved").await;

    maritime::set_source_gate(&state.db, "EMODNET_HA", true, "pending").await;
    assert_eq!(get_json(&app, ACTIVITIES, &jar, IP_GATES).await["total"], 0);
    assert_eq!(get_json(&app, FEATURES, &jar, IP_GATES).await["total"], 7);

    // Disabled EFIS/GFW rows exist in the generic table but never surface.
    let foreign: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE source IN ('EFIS', 'GFW')",
    )
    .fetch_one(&state.db)
    .await
    .expect("foreign rows");
    assert_eq!(foreign, 2);

    let all = get_json(&app, ACTIVITIES, &jar, IP_GATES).await;
    assert_eq!(all["total"], 0);
    let serialized = serde_json::to_string(&all).expect("serialize");
    assert!(!serialized.contains(FOREIGN_SENTINEL));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_partial_rows_return_200_with_nulls(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PARTIAL,
        "maritime-partial-admin",
        "maritime partial password",
    )
    .await;
    maritime::seed(&state.db).await;
    maritime::seed_partial_rows(&state.db).await;

    let features = get_json(
        &app,
        &format!("{FEATURES}?q=No%20geometry"),
        &jar,
        IP_PARTIAL,
    )
    .await;
    assert_eq!(features["total"], 1);
    assert!(features["items"][0]["geometry"].is_null());
    assert!(features["items"][0]["bbox"].is_null());
    assert_eq!(features["items"][0]["confidence"], "LOW");

    let habitats = get_json(&app, HABITATS, &jar, IP_PARTIAL).await;
    assert_eq!(habitats["total"], 3);
    let partial = item(&habitats, "external_id", "EUSeaMap_2025:partial-habitat-1");
    assert!(partial["eunis2019_code"].is_null());
    assert!(partial["eunis2019_description"].is_null());
    assert!(partial["eunis_level2"].is_null());
    assert!(partial["substrate"].is_null());
    assert!(partial["biozone"].is_null());
    assert_eq!(partial["confidence"], "MEDIUM");
    assert_geometry(&partial["geometry"], "MultiPolygon");
    assert_bbox(&partial["bbox"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_reads_never_expose_nc_sa_raw_or_write_regulatory_tables(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WRITES,
        "maritime-raw-admin",
        "maritime raw password",
    )
    .await;
    maritime::seed(&state.db).await;

    sqlx::query(
        "CREATE OR REPLACE FUNCTION reject_maritime_api_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'maritime API attempted to write %', TG_TABLE_NAME;
         END
         $$",
    )
    .execute(&state.db)
    .await
    .expect("reject function");

    for table in [
        "stations",
        "station_channels",
        "station_sources",
        "station_history",
        "network_sites",
        "broadcast_networks",
        "broadcast_multiplexes",
        "broadcast_sites",
        "broadcast_transmitters",
        "amateur_networks",
        "amateur_talkgroups",
        "amateur_nodes",
        "amateur_reflectors",
        "amateur_optouts",
    ] {
        let sql = format!(
            "CREATE TRIGGER reject_maritime_api_write
             BEFORE INSERT OR UPDATE OR DELETE ON {table}
             FOR EACH ROW EXECUTE FUNCTION reject_maritime_api_write()"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&state.db)
            .await
            .unwrap_or_else(|error| panic!("trigger on {table}: {error}"));
    }

    for uri in [
        ZONES,
        PORTS,
        FEATURES,
        BATHYMETRY,
        HABITATS,
        ACTIVITIES,
        "/api/v1/map/tiles/maritime_zones/0/0/0.mvt",
        "/api/v1/map/tiles/maritime_ports/0/0/0.mvt",
        "/api/v1/map/tiles/maritime_features/0/0/0.mvt",
        "/api/v1/map/tiles/bathymetry/0/0/0.mvt",
        "/api/v1/map/tiles/seabed_habitats/0/0/0.mvt",
        "/api/v1/map/tiles/human_activities/0/0/0.mvt",
    ] {
        let response = get(&app, uri, &jar, IP_WRITES).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let text = body_text(response).await;
        for sentinel in [NC_SA_SENTINEL, RAW_SENTINEL, FOREIGN_SENTINEL] {
            assert!(
                !text.contains(sentinel),
                "sentinel {sentinel} must never reach {uri}"
            );
        }
    }
}
