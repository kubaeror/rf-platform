//! Phase D3 station-to-external “nearby” API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test nearby -- --ignored`
//!
//! Every external group is source-gated and lifecycle-filtered. The fixtures
//! include inactive/retired/missing rows, an amateur opt-out, a disabled
//! amateur network, a 5G-only broadcast site, an expired-only site, a row
//! without a location, and `raw`/`tags`/`location_text` sentinels. The
//! latitude-aware maritime prefilter is exercised by a SIPAM point that sits
//! farther east than a naive symmetric `ST_Expand` would search.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.250";
const IP_MAIN: &str = "198.51.100.251";
const IP_GATE: &str = "198.51.100.252";
const IP_RADIUS: &str = "198.51.100.253";
const IP_ERRORS: &str = "198.51.100.254";

const RAW_SENTINEL: &str = "RAW_SECRET_NEARBY";
const TAGS_SENTINEL: &str = "TAGS_SECRET_NEARBY";
const LOCATION_TEXT_SENTINEL: &str = "LOCATION_TEXT_SECRET_NEARBY";

const STATION_ID: &str = "11111111-1111-4111-8111-111111111111";
const NO_LOCATION_STATION_ID: &str = "22222222-2222-4222-8222-222222222222";

const STATION_LAT: f64 = 52.2;
const STATION_LON: f64 = 21.0;

const CELL_NEAR_ID: &str = "LTE:260:1:1:1:1";
const CELL_MID_ID: &str = "GSM:260:2:2:2";
const CELL_FAR_ID: &str = "UMTS:260:3:3:3";
const CELL_INACTIVE_ID: &str = "LTE:260:1:4:4:4";
const PZK_OPTED_OUT_ID: &str = "pzk-opted-out";
const PZK_DISABLED_NETWORK_ID: &str = "pzk-disabled-network";

fn nearby_uri(id: &str, query: &str) -> String {
    if query.is_empty() {
        format!("/api/v1/stations/{id}/nearby")
    } else {
        format!("/api/v1/stations/{id}/nearby?{query}")
    }
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn groups(body: &Value) -> &Vec<Value> {
    body["groups"].as_array().expect("groups")
}

fn group<'a>(body: &'a Value, source: &str) -> Option<&'a Value> {
    groups(body).iter().find(|group| group["source"] == source)
}

fn item_ids(group: &Value) -> Vec<&str> {
    group["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("item id"))
        .collect()
}

fn assert_no_sentinels(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize nearby");

    for sentinel in [RAW_SENTINEL, TAGS_SENTINEL, LOCATION_TEXT_SENTINEL] {
        assert!(
            !serialized.contains(sentinel),
            "private source field leaked: {sentinel}"
        );
    }
    for field in ["\"raw\"", "\"tags\"", "\"location_text\""] {
        assert!(
            !serialized.contains(field),
            "private source field leaked: {field}"
        );
    }
}

async fn insert_station(pool: &PgPool, id: Uuid, location: Option<(f64, f64)>) {
    sqlx::query(
        "INSERT INTO stations
             (id, business_key, source_type, station_name, station_kind, location,
              status, data_quality, row_hash)
         VALUES ($1, $2, 'RRL', 'Nearby test station', 'FB',
                 CASE WHEN $3::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($4::float8, $3::float8), 4326)::geography
                 END,
                 'ACTIVE', 'HIGH', $5)",
    )
    .bind(id)
    .bind(format!("nearby-{id}"))
    .bind(location.map(|(_, lat)| lat))
    .bind(location.map(|(lon, _)| lon))
    .bind(format!("nearby-hash-{id}"))
    .execute(pool)
    .await
    .expect("station");
}

async fn insert_cell(
    pool: &PgPool,
    external_id: &str,
    lat: f64,
    lon: f64,
    active: bool,
    range_m: i32,
    samples: i32,
) {
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, range_m, samples,
              location, fetched_at, active, license, attribution, raw)
         VALUES ('OPENCELLID', $1, 'LTE', 260, 1, 1, 1, $2, $3,
                 ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography, now(), $6,
                 'CC BY-SA 4.0', 'Cell attribution', jsonb_build_object('marker', $7))",
    )
    .bind(external_id)
    .bind(range_m)
    .bind(samples)
    .bind(lon)
    .bind(lat)
    .bind(active)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("cell site");
}

#[allow(clippy::too_many_arguments)]
async fn insert_broadcast(
    pool: &PgPool,
    source_key: &str,
    suffix: &str,
    standard: &str,
    system: &str,
    lat: f64,
    lon: f64,
    current: bool,
) -> i64 {
    let network_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_networks
             (source_key, network_key, label, standard, scope, raw)
         VALUES ($1, $2, $3, $4, 'national', jsonb_build_object('marker', $5))
         RETURNING id",
    )
    .bind(source_key)
    .bind(format!("{source_key}:{suffix}"))
    .bind(format!("Network {suffix}"))
    .bind(standard)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("broadcast network");

    let multiplex_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              status, raw)
         VALUES ($1, $2, $3, '12B', 225648000, 'active', jsonb_build_object('marker', $4))
         RETURNING id",
    )
    .bind(network_id)
    .bind(source_key)
    .bind(format!("{source_key}:{suffix}:12B"))
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("broadcast multiplex");

    let site_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_sites
             (source_key, external_id, name, location, raw)
         VALUES ($1, $2, $3, ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                 jsonb_build_object('marker', $6))
         RETURNING id",
    )
    .bind(source_key)
    .bind(format!("{source_key}-site-{suffix}"))
    .bind(format!("Broadcast site {suffix}"))
    .bind(lon)
    .bind(lat)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("broadcast site");

    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, permit_status,
              is_current, system, row_hash, raw)
         VALUES ($1, $2, $3, $4, 'valid', $5, $6, $7,
                 jsonb_build_object('marker', $8))",
    )
    .bind(multiplex_id)
    .bind(site_id)
    .bind(source_key)
    .bind(format!("decision-{source_key}-{suffix}"))
    .bind(current)
    .bind(system)
    .bind(format!("transmitter-hash-{source_key}-{suffix}"))
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("broadcast transmitter");

    site_id
}

async fn insert_amateur_node(
    pool: &PgPool,
    network_id: &str,
    external_id: &str,
    lat: Option<f64>,
    lon: Option<f64>,
) {
    sqlx::query(
        "INSERT INTO amateur_nodes
             (network_id, external_id, callsign, name, modes, location, location_text,
              country_code, source_key, license, attribution, fetched_at, raw)
         VALUES ($1, $2, 'SP5TEST', $3, ARRAY['DMR'],
                 CASE WHEN $4::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($5::float8, $4::float8), 4326)::geography
                 END,
                 $6, 'PL', 'PZK', NULL, NULL, now(), jsonb_build_object('marker', $7))",
    )
    .bind(network_id)
    .bind(external_id)
    .bind(format!("PZK node {external_id}"))
    .bind(lat)
    .bind(lon)
    .bind(LOCATION_TEXT_SENTINEL)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("amateur node");
}

async fn insert_airport(
    pool: &PgPool,
    source: &str,
    external_id: &str,
    lat: f64,
    lon: f64,
    missing: bool,
) {
    sqlx::query(
        "INSERT INTO external_airports
             (source, external_id, ident, name, latitude, longitude, location,
              license, attribution, raw, missing_since)
         VALUES ($1, $2, 'EPWA', $3, $4, $5,
                 ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography,
                 NULL, NULL, jsonb_build_object('marker', $6),
                 CASE WHEN $7 THEN now() ELSE NULL END)",
    )
    .bind(source)
    .bind(external_id)
    .bind(format!("Airport {external_id}"))
    .bind(lat)
    .bind(lon)
    .bind(RAW_SENTINEL)
    .bind(missing)
    .execute(pool)
    .await
    .expect("airport");
}

async fn insert_external_site(pool: &PgPool, source: &str, external_id: &str, lat: f64, lon: f64) {
    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, location, tags, license,
              attribution, fetched_at)
         VALUES ($1, $2, 'TOWER', $3,
                 ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                 jsonb_build_object('marker', $6), 'ODbL-1.0', NULL, now())",
    )
    .bind(source)
    .bind(external_id)
    .bind(format!("OSM site {external_id}"))
    .bind(lon)
    .bind(lat)
    .bind(TAGS_SENTINEL)
    .execute(pool)
    .await
    .expect("external site");
}

async fn insert_maritime(
    pool: &PgPool,
    source: &str,
    external_id: &str,
    geometry: &str,
    retired: bool,
    source_url: &str,
) {
    sqlx::query(
        "INSERT INTO external_maritime_features
             (source, dataset, external_id, feature_type, name, geom, attributes,
              license, attribution, source_url, retired_at)
         VALUES ($1, 'test', $2, 'POINT', $3,
                 ST_GeomFromText($4, 4326),
                 jsonb_build_object('marker', $5, 'description', $6),
                 'CC BY 3.0 PL', 'Maritime attribution', $7,
                 CASE WHEN $8 THEN now() ELSE NULL END)",
    )
    .bind(source)
    .bind(external_id)
    .bind(format!("Maritime feature {external_id}"))
    .bind(geometry)
    .bind(RAW_SENTINEL)
    .bind(LOCATION_TEXT_SENTINEL)
    .bind(source_url)
    .bind(retired)
    .execute(pool)
    .await
    .expect("maritime feature");
}

/// Seeds the full nearby fixture set. Cell 1 is ~0.34 km from the station,
/// cell 2 ~1.37 km, and cell 3 ~13.7 km. The SIPAM point sits 0.05° east
/// (~3.4 km), outside a naive 5 km / 111.32 km symmetric expand but inside the
/// latitude-aware longitude expand at 52.2° N.
async fn seed(pool: &PgPool) {
    insert_station(
        pool,
        Uuid::parse_str(STATION_ID).expect("station uuid"),
        Some((STATION_LON, STATION_LAT)),
    )
    .await;
    insert_station(
        pool,
        Uuid::parse_str(NO_LOCATION_STATION_ID).expect("no location uuid"),
        None,
    )
    .await;

    insert_cell(pool, CELL_NEAR_ID, 52.2005, 21.005, true, 1500, 12).await;
    insert_cell(pool, CELL_MID_ID, 52.2, 21.02, true, 9000, 4).await;
    insert_cell(pool, CELL_FAR_ID, 52.2, 21.2, true, 1000, 1).await;
    insert_cell(pool, CELL_INACTIVE_ID, 52.2006, 21.006, false, 500, 2).await;

    insert_broadcast(
        pool,
        "UKE_DAB",
        "dab-current",
        "DAB",
        "T-DAB",
        52.201,
        21.001,
        true,
    )
    .await;
    insert_broadcast(
        pool,
        "UKE_DAB",
        "dab-expired",
        "DAB",
        "T-DAB",
        52.202,
        21.002,
        false,
    )
    .await;
    insert_broadcast(
        pool,
        "UKE_DVB",
        "dvb-current",
        "DVB-T2",
        "DVB-T2",
        52.202,
        21.002,
        true,
    )
    .await;
    insert_broadcast(
        pool,
        "UKE_DVB",
        "dvb-5g",
        "5G_BROADCAST",
        "5G Broadcast",
        52.203,
        21.003,
        true,
    )
    .await;
    insert_broadcast(
        pool,
        "UKE_DVB",
        "dvb-expired",
        "DVB-T2",
        "DVB-T2",
        52.204,
        21.004,
        false,
    )
    .await;

    insert_amateur_node(pool, "PZK", "pzk-visible", Some(52.206), Some(21.006)).await;
    insert_amateur_node(pool, "PZK", PZK_OPTED_OUT_ID, Some(52.207), Some(21.007)).await;
    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('PZK', $1, 'test opt-out')",
    )
    .bind(PZK_OPTED_OUT_ID)
    .execute(pool)
    .await
    .expect("PZK opt-out");
    sqlx::query(
        "INSERT INTO amateur_networks
             (network_id, name, mode, source_key, license, attribution, enabled)
         VALUES ('PZK_ALT', 'Disabled PZK test', 'MULTI', 'PZK', NULL, NULL, false)",
    )
    .execute(pool)
    .await
    .expect("disabled PZK network");
    insert_amateur_node(
        pool,
        "PZK_ALT",
        PZK_DISABLED_NETWORK_ID,
        Some(52.207),
        Some(21.007),
    )
    .await;
    insert_amateur_node(pool, "PZK", "pzk-no-location", None, None).await;

    insert_airport(
        pool,
        "OURAIRPORTS",
        "airport-visible",
        52.208,
        21.008,
        false,
    )
    .await;
    insert_airport(pool, "OURAIRPORTS", "airport-missing", 52.209, 21.009, true).await;
    insert_airport(
        pool,
        "OPENAIP",
        "airport-pending-source",
        52.21,
        21.01,
        false,
    )
    .await;

    insert_external_site(pool, "OSM", "osm-visible", 52.211, 21.011).await;
    insert_external_site(pool, "REPEATERBOOK", "repeaterbook-hidden", 52.212, 21.012).await;
    insert_external_site(pool, "UKE_HOTSPOTS", "hotspot-hidden", 52.213, 21.013).await;

    insert_maritime(
        pool,
        "SIPAM",
        "sipam-point",
        "POINT(21.05 52.2)",
        false,
        "https://example.test/sipam/point",
    )
    .await;
    insert_maritime(
        pool,
        "SIPAM",
        "sipam-polygon",
        "POLYGON((21.0 52.19,21.01 52.19,21.01 52.2,21.0 52.2,21.0 52.19))",
        false,
        "https://example.test/sipam/polygon",
    )
    .await;
    insert_maritime(
        pool,
        "SIPAM",
        "sipam-retired",
        "POINT(21.005 52.205)",
        true,
        "https://example.test/sipam/retired",
    )
    .await;
    insert_maritime(
        pool,
        "EMODNET_HA",
        "emodnet-point",
        "POINT(21.051 52.201)",
        false,
        "https://example.test/emodnet/point",
    )
    .await;
    insert_maritime(
        pool,
        "EFIS",
        "efis-disabled",
        "POINT(21.004 52.203)",
        false,
        "https://example.test/efis/point",
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = get(
        &app,
        &nearby_uri(STATION_ID, "radius_m=5000&limit=50"),
        &CookieJar::default(),
        IP_AUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_returns_source_gated_groups_with_lifecycle_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MAIN,
        "nearby-main-admin",
        "nearby main password",
    )
    .await;
    seed(&state.db).await;

    let body = get_json(
        &app,
        &nearby_uri(STATION_ID, "radius_m=5000&limit=50"),
        &jar,
        IP_MAIN,
    )
    .await;
    assert_no_sentinels(&body);

    assert_eq!(body["station_id"], STATION_ID);
    assert_eq!(body["radius_m"], 5000);
    assert_eq!(body["station_location"]["lat"], STATION_LAT);
    assert_eq!(body["station_location"]["lon"], STATION_LON);

    let sources: Vec<&str> = groups(&body)
        .iter()
        .map(|group| group["source"].as_str().expect("source"))
        .collect();
    assert_eq!(
        sources,
        [
            "OPENCELLID",
            "UKE_DAB",
            "UKE_DVB",
            "PZK",
            "OURAIRPORTS",
            "OSM",
            "SIPAM",
            "EMODNET_HA",
        ]
    );

    let cell = group(&body, "OPENCELLID").expect("cell group");
    assert_eq!(cell["kind"], "CELL_SITES");
    assert_eq!(cell["count"], 2);
    assert_eq!(cell["truncated"], false);
    let cell_items = cell["items"].as_array().expect("cell items");
    assert_eq!(cell_items.len(), 2);
    assert_eq!(cell_items[0]["id"], CELL_NEAR_ID);
    assert_eq!(cell_items[1]["id"], CELL_MID_ID);
    assert_eq!(cell_items[0]["precision"], "estimated");
    assert_eq!(cell_items[0]["range_m"], 1500);
    assert_eq!(cell_items[0]["samples"], 12);
    assert_eq!(cell_items[0]["name"], Value::Null);
    let first_distance = cell_items[0]["distance_m"].as_f64().expect("distance");
    let second_distance = cell_items[1]["distance_m"].as_f64().expect("distance");
    assert!(first_distance > 0.0 && first_distance < second_distance);
    assert!(
        !item_ids(cell).contains(&CELL_INACTIVE_ID),
        "inactive cell must be excluded"
    );
    assert!(
        !item_ids(cell).contains(&CELL_FAR_ID),
        "cell outside the radius must be excluded"
    );

    let dab = group(&body, "UKE_DAB").expect("DAB group");
    assert_eq!(dab["kind"], "BROADCAST");
    assert_eq!(dab["count"], 1);
    assert_eq!(item_ids(dab), ["UKE_DAB-site-dab-current"]);
    assert_eq!(dab["license"], "CC BY 4.0");
    assert!(
        dab["attribution"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(dab["items"][0]["license"], dab["license"]);
    assert_eq!(dab["items"][0]["attribution"], dab["attribution"]);

    let dvb = group(&body, "UKE_DVB").expect("DVB group");
    assert_eq!(dvb["kind"], "BROADCAST");
    assert_eq!(dvb["count"], 1);
    assert_eq!(item_ids(dvb), ["UKE_DVB-site-dvb-current"]);
    assert!(
        !item_ids(dvb).contains(&"UKE_DVB-site-dvb-5g"),
        "5G-only broadcast must not enter the DVB group"
    );
    assert!(
        !item_ids(dvb).contains(&"UKE_DVB-site-dvb-expired"),
        "expired-only broadcast must not enter the DVB group"
    );

    let pzk = group(&body, "PZK").expect("PZK group");
    assert_eq!(pzk["kind"], "AMATEUR");
    assert_eq!(pzk["count"], 1);
    assert_eq!(item_ids(pzk), ["pzk-visible"]);
    assert!(
        !item_ids(pzk).contains(&PZK_OPTED_OUT_ID),
        "PZK opt-out must be excluded"
    );
    assert!(
        !item_ids(pzk).contains(&PZK_DISABLED_NETWORK_ID),
        "a node on a disabled network must be excluded"
    );
    assert!(
        pzk["items"][0]["license"]
            .as_str()
            .is_some_and(|value| value.contains("PZK")),
        "PZK licence falls back to source_catalog"
    );

    let aviation = group(&body, "OURAIRPORTS").expect("airport group");
    assert_eq!(aviation["kind"], "AVIATION");
    assert_eq!(aviation["count"], 1);
    assert_eq!(item_ids(aviation), ["airport-visible"]);
    assert!(
        !item_ids(aviation).contains(&"airport-missing"),
        "missing airport must be excluded"
    );
    assert!(
        !item_ids(aviation).contains(&"airport-pending-source"),
        "only OurAirports is in the aviation group"
    );
    assert_eq!(aviation["items"][0]["license"], aviation["license"]);
    assert_eq!(aviation["items"][0]["attribution"], aviation["attribution"]);

    let osm = group(&body, "OSM").expect("OSM group");
    assert_eq!(osm["kind"], "OSM");
    assert_eq!(osm["count"], 1);
    assert_eq!(item_ids(osm), ["osm-visible"]);
    assert!(
        !item_ids(osm).contains(&"repeaterbook-hidden")
            && !item_ids(osm).contains(&"hotspot-hidden"),
        "OSM group is only external_sites.source = 'OSM'"
    );
    assert_eq!(osm["items"][0]["license"], "ODbL-1.0");
    assert_eq!(osm["items"][0]["attribution"], osm["attribution"]);

    let sipam = group(&body, "SIPAM").expect("SIPAM group");
    assert_eq!(sipam["kind"], "MARITIME");
    assert_eq!(sipam["count"], 1);
    assert_eq!(item_ids(sipam), ["sipam-point"]);
    assert!(
        !item_ids(sipam).contains(&"sipam-polygon"),
        "non-point maritime geometry must be excluded"
    );
    assert!(
        !item_ids(sipam).contains(&"sipam-retired"),
        "retired maritime feature must be excluded"
    );
    assert_eq!(
        sipam["items"][0]["source_url"],
        "https://example.test/sipam/point"
    );

    let emodnet = group(&body, "EMODNET_HA").expect("EMODNET_HA group");
    assert_eq!(emodnet["kind"], "MARITIME");
    assert_eq!(emodnet["count"], 1);
    assert_eq!(item_ids(emodnet), ["emodnet-point"]);
    assert!(
        !item_ids(emodnet).contains(&"efis-disabled"),
        "disabled EFIS source must be excluded"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_hides_disabled_and_pending_sources_without_leaking_counts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "nearby-gate-admin",
        "nearby gate password",
    )
    .await;
    seed(&state.db).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OPENCELLID'")
        .execute(&state.db)
        .await
        .expect("disable OPENCELLID");
    sqlx::query("UPDATE source_catalog SET license_status = 'pending' WHERE key = 'UKE_DVB'")
        .execute(&state.db)
        .await
        .expect("pending UKE_DVB");
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'PZK'")
        .execute(&state.db)
        .await
        .expect("disable PZK");

    let body = get_json(
        &app,
        &nearby_uri(STATION_ID, "radius_m=5000&limit=50"),
        &jar,
        IP_GATE,
    )
    .await;
    assert_no_sentinels(&body);

    let sources: Vec<&str> = groups(&body)
        .iter()
        .map(|group| group["source"].as_str().expect("source"))
        .collect();
    assert_eq!(
        sources,
        ["UKE_DAB", "OURAIRPORTS", "OSM", "SIPAM", "EMODNET_HA"]
    );
    for hidden in ["OPENCELLID", "UKE_DVB", "PZK"] {
        assert!(
            group(&body, hidden).is_none(),
            "{hidden} must not leak a group or count"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_radius_changes_the_cell_group_and_is_bounded(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RADIUS,
        "nearby-radius-admin",
        "nearby radius password",
    )
    .await;
    seed(&state.db).await;

    let small = get_json(
        &app,
        &nearby_uri(STATION_ID, "radius_m=1000&limit=50"),
        &jar,
        IP_RADIUS,
    )
    .await;
    assert_eq!(group(&small, "OPENCELLID").expect("cell group")["count"], 1);

    let large = get_json(
        &app,
        &nearby_uri(STATION_ID, "radius_m=50000&limit=50"),
        &jar,
        IP_RADIUS,
    )
    .await;
    assert_eq!(group(&large, "OPENCELLID").expect("cell group")["count"], 3);

    for query in [
        "radius_m=99",
        "radius_m=50001",
        "radius_m=0",
        "limit=0",
        "limit=101",
    ] {
        let response = get(&app, &nearby_uri(STATION_ID, query), &jar, IP_RADIUS).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_caps_the_total_items_across_groups(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RADIUS,
        "nearby-truncation-admin",
        "nearby truncation password",
    )
    .await;
    seed(&state.db).await;

    let body = get_json(
        &app,
        &nearby_uri(STATION_ID, "radius_m=5000&limit=2"),
        &jar,
        IP_RADIUS,
    )
    .await;

    let all_items: usize = groups(&body)
        .iter()
        .map(|group| group["items"].as_array().expect("items").len())
        .sum();
    assert_eq!(all_items, 2);

    let cell = group(&body, "OPENCELLID").expect("cell group");
    assert_eq!(cell["count"], 2);
    assert_eq!(cell["items"].as_array().expect("cell items").len(), 2);
    assert_eq!(cell["truncated"], false);

    let dab = group(&body, "UKE_DAB").expect("DAB group");
    assert_eq!(dab["count"], 1);
    assert_eq!(dab["items"].as_array().expect("DAB items").len(), 0);
    assert_eq!(dab["truncated"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_returns_an_explicit_empty_result_without_a_station_location(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MAIN,
        "nearby-no-location-admin",
        "nearby no location password",
    )
    .await;
    seed(&state.db).await;

    let body = get_json(
        &app,
        &nearby_uri(NO_LOCATION_STATION_ID, "radius_m=5000&limit=50"),
        &jar,
        IP_MAIN,
    )
    .await;

    assert_eq!(body["station_id"], NO_LOCATION_STATION_ID);
    assert_eq!(body["radius_m"], 5000);
    assert!(body["station_location"].is_null());
    assert_eq!(groups(&body).len(), 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_rejects_unknown_stations_as_of_and_invalid_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ERRORS,
        "nearby-errors-admin",
        "nearby errors password",
    )
    .await;
    seed(&state.db).await;

    let unknown = Uuid::new_v4();
    let response = get(
        &app,
        &nearby_uri(&unknown.to_string(), "radius_m=5000&limit=50"),
        &jar,
        IP_ERRORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = get(
        &app,
        &nearby_uri(STATION_ID, "radius_m=5000&limit=50&as_of=2026-01-01"),
        &jar,
        IP_ERRORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
