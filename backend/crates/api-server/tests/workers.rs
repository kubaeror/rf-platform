//! Worker catalog, detail, patch, and run-history API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test workers -- --ignored`

mod common;

use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_DEFAULT: &str = "203.0.113.91";
const IP_HEALTH: &str = "203.0.113.90";
const IP_FILTERS: &str = "203.0.113.92";
const IP_SORTS: &str = "203.0.113.93";
const IP_DETAIL: &str = "203.0.113.94";
const IP_PATCH_ADMIN: &str = "203.0.113.95";
const IP_PATCH_USER: &str = "203.0.113.96";
const IP_PATCH_ANON: &str = "203.0.113.97";
const IP_PATCH_LICENSE: &str = "203.0.113.98";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    body: Value,
) -> Response {
    send(app, request(method, uri, ip, jar, true, Some(body))).await
}

fn names(body: &Value) -> Vec<String> {
    body["workers"]
        .as_array()
        .expect("workers array")
        .iter()
        .map(|worker| worker["worker"].as_str().expect("worker name").to_string())
        .collect()
}

fn worker<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["workers"]
        .as_array()
        .expect("workers array")
        .iter()
        .find(|worker| worker["worker"] == name)
        .unwrap_or_else(|| panic!("missing worker {name}: {body}"))
}

async fn list_names(app: &Router, jar: &CookieJar, ip: &str, query: &str) -> Vec<String> {
    let response = get(app, &format!("/api/v1/admin/workers?{query}"), jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{query}");
    names(&body_json(response).await)
}

async fn assert_bad_request(app: &Router, jar: &CookieJar, ip: &str, query: &str) {
    let response = get(app, &format!("/api/v1/admin/workers?{query}"), jar, ip).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "{query} must be rejected"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_catalog_seed_is_present_and_reapplying_it_is_idempotent(pool: PgPool) {
    let source_keys: Vec<String> =
        sqlx::query_scalar("SELECT key FROM source_catalog ORDER BY key")
            .fetch_all(&pool)
            .await
            .expect("source catalog");

    let expected_sources = vec![
        "AIRPORT",
        "ALLSTAR",
        "AMATEUR",
        "ANACOM_COVERAGE",
        "APRS_IS",
        "ARCEP_COVERAGE",
        "BAXTEL",
        "BEACONDB",
        "BGP_TOOLS",
        "BRANDMEISTER",
        "BRANDMEISTER_TALKGROUPS",
        "BROADCAST_RADIO",
        "BROADCAST_TV",
        "BTS_MATCH",
        "CAIDA_AS_RANK",
        "CAIDA_ITDK",
        "CEF_TEN_T",
        "CELESTRAK",
        "CLOUD_CDN_POPS",
        "CLOUDFLARE_RADAR",
        "CLOUDSCENE",
        "DATACENTER_MAP",
        "DATACENTERS_COM",
        "DVREF",
        "EDF_DC_BENCHMARKS",
        "EFIS",
        "EMODNET_BATHY",
        "EMODNET_HA",
        "EMODNET_HABITATS",
        "ENTSOE_TRANSPARENCY",
        "EU_BROADBAND_COVERAGE",
        "EU_DESI_DIGITAL_DECADE",
        "EU_EED_DC_REPORTING",
        "EU_NATIONAL_COVERAGE",
        "EUROSTAT_GISCO",
        "FACILITY_ENERGY_PUBLIC",
        "FCC_FSS",
        "FCC_SUBMARINE_LANDING_LICENSES",
        "FIBERLOCATOR",
        "FM_POLAND",
        "GEONAMES",
        "GFW",
        "GHSL_UCDB",
        "GIOS",
        "GLOBAL_ENERGY_MONITOR",
        "GLOBAL_SOLAR_ATLAS",
        "GLOBAL_WIND_ATLAS",
        "GREENCALCULUS_PUE_WUE",
        "GSM",
        "HELCOM_CABLES",
        "ICES_DATA",
        "INFRAPEDIA",
        "IODA",
        "ISOC_PULSE",
        "IT_AGCOM_COVERAGE",
        "ITU_BBMAPS",
        "ITU_DATAHUB_BANDWIDTH",
        "ITU_SNS",
        "IX_F_IXPDB",
        "IXP_TRAFFIC_OPTIONAL",
        "KRRIT",
        "LIGHTSOURCE",
        "LORAWAN",
        "M17",
        "MARINE_REGIONS",
        "MESHCORE",
        "MESHTASTIC",
        "MLAB_NDT",
        "NATURAL_EARTH",
        "NLR_ESIF_BENCHMARKS",
        "NOAA_SWPC",
        "OFCOM_CONNECTED_NATIONS",
        "OOKLA_OPEN",
        "OONI",
        "OPENAIP",
        "OPENCELLID",
        "OPEN_FIBRE_DATA",
        "OSM",
        "OSPAR_ODIMS",
        "OURAIRPORTS",
        "PCH_IXP_DIRECTORY",
        "PEERINGDB",
        "PKP",
        "PWP",
        "PZK",
        "RADIOID",
        "RADIOLINK",
        "REGISTRY",
        "REPEATERBOOK",
        "RIPE_ATLAS",
        "RIPE_RIS",
        "RIPESTAT",
        "ROUTEVIEWS",
        "RPKI_RIPE",
        "RRL",
        "RTR_BROADBAND_ATLAS",
        "SATNOGS",
        "SIPAM",
        "SONDEHUB",
        "SUBMARINE_NETWORKS",
        "TELEGEOGRAPHY",
        "TOPOLOGY_ZOO",
        "UKE_DAB",
        "UKE_DVB",
        "UKE_HOTSPOTS",
        "UKE_NUMBERING",
        "UKE_SIIB_BROADBAND",
        "UKE_TELECOM_OPERATORS",
        "UKE_UNLICENSED_EQUIPMENT",
        "UNEP_MAP",
        "VETRO_FIBERMAP",
        "WEBSDR",
        "WIKIDATA",
        "WORLD_BANK_BANDWIDTH",
        "WRI_AQUEDUCT",
        "WRI_POWER_PLANTS",
    ];
    assert_eq!(
        source_keys, expected_sources,
        "the seeded source catalog matches the migration seed set"
    );

    #[allow(clippy::type_complexity)]
    let workers: Vec<(
        String,
        Option<String>,
        String,
        String,
        String,
        String,
        String,
        String,
        i16,
        bool,
        bool,
        bool,
        Option<i32>,
    )> = sqlx::query_as(
        "SELECT worker, source_key, category, data_category, worker_kind, fetch_mode, \
                deployment_kind, health_mode, priority, enabled, needs_network, \
                needs_secrets, retention_days \
         FROM worker_catalog ORDER BY worker",
    )
    .fetch_all(&pool)
    .await
    .expect("worker catalog");

    assert_eq!(workers.len(), 45, "all deployed workers are seeded");
    let expected = [
        (
            "allstar-nodes",
            Some("ALLSTAR"),
            "AMATEUR",
            "AMATEUR",
            "FETCH_SYNC",
            "HTTP_CSV",
            "service",
            "interval",
            90,
            true,
            true,
            false,
            None,
        ),
        (
            "aprs",
            Some("APRS_IS"),
            "LIVE_RF",
            "LIVE_NODES",
            "LIVE_STREAM",
            "TCP",
            "service",
            "stream",
            100,
            false,
            true,
            false,
            Some(2),
        ),
        (
            "brandmeister",
            Some("BRANDMEISTER"),
            "LIVE_RF",
            "LIVE_NODES",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            100,
            true,
            true,
            false,
            Some(90),
        ),
        (
            "brandmeister-talkgroups",
            Some("BRANDMEISTER_TALKGROUPS"),
            "AMATEUR",
            "AMATEUR",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            90,
            true,
            true,
            false,
            None,
        ),
        (
            "bts-matcher",
            Some("BTS_MATCH"),
            "DERIVED",
            "NETWORK_SITES",
            "DERIVED",
            "DATABASE",
            "service",
            "interval",
            80,
            true,
            false,
            false,
            None,
        ),
        (
            "c13-atlas",
            Some("RIPE_ATLAS"),
            "GEOSPATIAL",
            "GEOSPATIAL",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            50,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "c13-peeringdb",
            Some("PEERINGDB"),
            "NETWORK_INFRA",
            "NETWORK_FACILITIES",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            51,
            true,
            true,
            false,
            None,
        ),
        (
            "celestrak-worker",
            Some("CELESTRAK"),
            "EXTERNAL_STATIC",
            "SATELLITES",
            "FETCH_SYNC",
            "HTTP_CSV",
            "service",
            "interval",
            220,
            true,
            true,
            false,
            None,
        ),
        (
            "cloudflare-radar",
            Some("CLOUDFLARE_RADAR"),
            "NETWORK_INFRA",
            "ANALYTICS",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            72,
            true,
            true,
            true,
            Some(730),
        ),
        (
            "dvref-ysf",
            Some("DVREF"),
            "AMATEUR",
            "AMATEUR",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            90,
            false,
            true,
            true,
            None,
        ),
        (
            "efis-spectrum",
            Some("EFIS"),
            "SPECTRUM",
            "SPECTRUM",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            244,
            false,
            true,
            false,
            None,
        ),
        (
            "emodnet-bathymetry",
            Some("EMODNET_BATHY"),
            "MARITIME",
            "MARITIME",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            241,
            true,
            true,
            false,
            None,
        ),
        (
            "emodnet-ha-cables",
            Some("EMODNET_HA"),
            "NETWORK_INFRA",
            "SUBMARINE_CABLES",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            71,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "emodnet-human-activities",
            Some("EMODNET_HA"),
            "MARITIME",
            "MARITIME",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            243,
            true,
            true,
            false,
            None,
        ),
        (
            "emodnet-seabed-habitats",
            Some("EMODNET_HABITATS"),
            "MARITIME",
            "MARITIME",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            242,
            true,
            true,
            false,
            None,
        ),
        (
            "fm-poland",
            Some("FM_POLAND"),
            "LIVE_RF",
            "LIVE_NODES",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            100,
            true,
            true,
            false,
            Some(90),
        ),
        (
            "geonames-cities-europe",
            Some("GEONAMES"),
            "NETWORK_INFRA",
            "NETWORK_CITIES",
            "FETCH_SYNC",
            "HTTP_ZIP",
            "service",
            "interval",
            60,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "gfw-fishing",
            Some("GFW"),
            "MARITIME",
            "MARITIME",
            "FETCH_SYNC",
            "HTTP_POST",
            "service",
            "interval",
            245,
            false,
            true,
            true,
            None,
        ),
        (
            "gios-air-quality",
            Some("GIOS"),
            "ENVIRONMENT",
            "WEATHER",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            60,
            true,
            true,
            false,
            Some(30),
        ),
        (
            "lorawan-gateways",
            Some("LORAWAN"),
            "MESH_LORA",
            "LIVE_NODES",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            80,
            false,
            true,
            false,
            Some(30),
        ),
        (
            "m17-reflectors",
            Some("M17"),
            "AMATEUR",
            "AMATEUR",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            90,
            true,
            true,
            false,
            None,
        ),
        (
            "meshcore",
            Some("MESHCORE"),
            "MESH_LORA",
            "LIVE_NODES",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            80,
            false,
            true,
            false,
            Some(30),
        ),
        (
            "meshtastic",
            Some("MESHTASTIC"),
            "MESH_LORA",
            "LIVE_NODES",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            80,
            true,
            true,
            false,
            Some(30),
        ),
        (
            "network-history-snapshot",
            None,
            "NETWORK_INFRA",
            "ANALYTICS",
            "FETCH_SYNC",
            "DATABASE",
            "service",
            "interval",
            73,
            true,
            false,
            false,
            Some(3650),
        ),
        (
            "noaa-swpc-worker",
            Some("NOAA_SWPC"),
            "ENVIRONMENT",
            "WEATHER",
            "LIVE_POLL",
            "HTTP_JSON",
            "service",
            "interval",
            70,
            true,
            true,
            false,
            Some(365),
        ),
        (
            "openaip-worker",
            Some("OPENAIP"),
            "EXTERNAL_STATIC",
            "GEOSPATIAL",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            210,
            false,
            true,
            false,
            None,
        ),
        (
            "opencellid",
            Some("OPENCELLID"),
            "CELLULAR",
            "CELL_SITES",
            "BATCH_INGEST",
            "HTTP_ZIP",
            "service",
            "interval",
            50,
            true,
            true,
            true,
            Some(730),
        ),
        (
            "osm-network-routes",
            Some("OSM"),
            "NETWORK_INFRA",
            "NETWORK_ROUTES",
            "FETCH_SYNC",
            "HTTP_POST",
            "service",
            "interval",
            70,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "osm-overpass-worker",
            Some("OSM"),
            "GEOSPATIAL",
            "EXTERNAL_SITES",
            "FETCH_SYNC",
            "HTTP_POST",
            "service",
            "interval",
            40,
            true,
            true,
            false,
            Some(365),
        ),
        (
            "ourairports-worker",
            Some("OURAIRPORTS"),
            "EXTERNAL_STATIC",
            "GEOSPATIAL",
            "FETCH_SYNC",
            "HTTP_CSV",
            "service",
            "interval",
            200,
            true,
            true,
            false,
            None,
        ),
        (
            "pzk-repeaters",
            Some("PZK"),
            "AMATEUR",
            "AMATEUR",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            90,
            true,
            true,
            false,
            None,
        ),
        (
            "radioid",
            Some("RADIOID"),
            "EXTERNAL_STATIC",
            "CALLSIGNS",
            "FETCH_SYNC",
            "HTTP_CSV",
            "service",
            "interval",
            100,
            true,
            true,
            false,
            None,
        ),
        (
            "repeaterbook",
            Some("REPEATERBOOK"),
            "EXTERNAL_STATIC",
            "EXTERNAL_SITES",
            "FETCH_SYNC",
            "MANUAL",
            "service",
            "interval",
            100,
            true,
            false,
            false,
            None,
        ),
        (
            "satnogs-worker",
            Some("SATNOGS"),
            "EXTERNAL_STATIC",
            "SATELLITES",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            230,
            true,
            true,
            false,
            None,
        ),
        (
            "sipam-maritime",
            Some("SIPAM"),
            "MARITIME",
            "MARITIME",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            240,
            true,
            true,
            false,
            None,
        ),
        (
            "sondehub",
            Some("SONDEHUB"),
            "LIVE_RF",
            "LIVE_AIRCRAFT",
            "LIVE_STREAM",
            "WEBSOCKET",
            "service",
            "stream",
            100,
            true,
            true,
            false,
            Some(7),
        ),
        (
            "uke-dab-worker",
            Some("UKE_DAB"),
            "BROADCAST",
            "BROADCAST",
            "FETCH_SYNC",
            "HTTP_ZIP",
            "service",
            "interval",
            50,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "uke-dvb-worker",
            Some("UKE_DVB"),
            "BROADCAST",
            "BROADCAST",
            "FETCH_SYNC",
            "HTTP_ZIP",
            "service",
            "interval",
            50,
            true,
            true,
            false,
            Some(3650),
        ),
        (
            "uke-hotspots-worker",
            Some("UKE_HOTSPOTS"),
            "UKE_OPEN_DATA",
            "EXTERNAL_SITES",
            "FETCH_SYNC",
            "HTTP_XLSX",
            "service",
            "interval",
            100,
            true,
            true,
            false,
            None,
        ),
        (
            "uke-numbering-worker",
            Some("UKE_NUMBERING"),
            "UKE_OPEN_DATA",
            "NUMBERING",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            140,
            true,
            true,
            false,
            None,
        ),
        (
            "uke-siib-broadband-worker",
            Some("UKE_SIIB_BROADBAND"),
            "UKE_OPEN_DATA",
            "BROADBAND",
            "FETCH_SYNC",
            "HTTP_ZIP",
            "service",
            "interval",
            130,
            true,
            true,
            false,
            None,
        ),
        (
            "uke-telecom-operators-worker",
            Some("UKE_TELECOM_OPERATORS"),
            "UKE_OPEN_DATA",
            "OPERATORS",
            "FETCH_SYNC",
            "HTTP_CSV",
            "service",
            "interval",
            110,
            true,
            true,
            false,
            None,
        ),
        (
            "uke-unlicensed-equipment-worker",
            Some("UKE_UNLICENSED_EQUIPMENT"),
            "UKE_OPEN_DATA",
            "EQUIPMENT",
            "FETCH_SYNC",
            "HTTP_ZIP",
            "service",
            "interval",
            120,
            true,
            true,
            false,
            None,
        ),
        (
            "web-sdr",
            Some("WEBSDR"),
            "LIVE_RF",
            "LIVE_NODES",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            100,
            true,
            true,
            false,
            Some(7),
        ),
        (
            "worldbank-bandwidth",
            Some("WORLD_BANK_BANDWIDTH"),
            "NETWORK_INFRA",
            "ANALYTICS",
            "FETCH_SYNC",
            "HTTP_JSON",
            "service",
            "interval",
            75,
            false,
            true,
            false,
            Some(3650),
        ),
    ];

    for expected in expected {
        let row = workers
            .iter()
            .find(|row| row.0 == expected.0)
            .unwrap_or_else(|| panic!("missing seeded worker {}", expected.0));
        assert_eq!(row.1.as_deref(), expected.1, "source key");
        assert_eq!(row.2, expected.2, "category");
        assert_eq!(row.3, expected.3, "data category");
        assert_eq!(row.4, expected.4, "worker kind");
        assert_eq!(row.5, expected.5, "fetch mode");
        assert_eq!(row.6, expected.6, "deployment kind");
        assert_eq!(row.7, expected.7, "health mode");
        assert_eq!(row.8, expected.8, "priority");
        assert_eq!(row.9, expected.9, "enabled");
        assert_eq!(row.10, expected.10, "needs network");
        assert_eq!(row.11, expected.11, "needs secrets");
        assert_eq!(row.12, expected.12, "retention");
    }

    // Re-running the seed statements must not duplicate rows or overwrite a
    // local operator edit.
    sqlx::query("UPDATE worker_catalog SET priority = 55 WHERE worker = 'brandmeister'")
        .execute(&pool)
        .await
        .expect("local edit");

    let migration = include_str!("../../../migrations/0020_source_worker_catalog.sql");
    let seed = migration
        .split_once("INSERT INTO source_catalog")
        .map(|(_, rest)| format!("INSERT INTO source_catalog{rest}"))
        .expect("migration has a source seed section");
    // The SQL is the checked-in seed section, not request data.
    sqlx::raw_sql(sqlx::AssertSqlSafe(seed))
        .execute(&pool)
        .await
        .expect("the seed is idempotent");

    let source_count: i64 = sqlx::query_scalar("SELECT count(*) FROM source_catalog")
        .fetch_one(&pool)
        .await
        .expect("source count");
    let worker_count: i64 = sqlx::query_scalar("SELECT count(*) FROM worker_catalog")
        .fetch_one(&pool)
        .await
        .expect("worker count");
    let priority: i16 =
        sqlx::query_scalar("SELECT priority FROM worker_catalog WHERE worker = 'brandmeister'")
            .fetch_one(&pool)
            .await
            .expect("priority");

    assert_eq!(source_count, 116);
    assert_eq!(worker_count, 45);
    assert_eq!(priority, 55, "ON CONFLICT DO NOTHING keeps local edits");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_seed_metadata_is_complete_and_external_tables_start_empty(pool: PgPool) {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, String, String, bool, String, String, bool)> = sqlx::query_as(
        "SELECT key, category, auth_mode, key_free, license_status, data_freshness, enabled \
         FROM source_catalog ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("source catalog metadata");

    let expected = [
        (
            "AIRPORT",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "ALLSTAR",
            "AMATEUR",
            "FREE_NO_KEY",
            true,
            "approved",
            "HOURLY",
            true,
        ),
        (
            "AMATEUR",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "ANACOM_COVERAGE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "APRS_IS",
            "LIVE_RF",
            "FREE_NO_KEY",
            true,
            "pending",
            "LIVE",
            false,
        ),
        (
            "ARCEP_COVERAGE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "BAXTEL",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "BEACONDB",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "BGP_TOOLS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "BRANDMEISTER",
            "LIVE_RF",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "BRANDMEISTER_TALKGROUPS",
            "AMATEUR",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "BROADCAST_RADIO",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "BROADCAST_TV",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "BTS_MATCH",
            "DERIVED",
            "NO_API",
            true,
            "approved",
            "HOURLY",
            true,
        ),
        (
            "CAIDA_AS_RANK",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "CAIDA_ITDK",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "CEF_TEN_T",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "CELESTRAK",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "HOURLY",
            true,
        ),
        (
            "CLOUD_CDN_POPS",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "CLOUDFLARE_RADAR",
            "NETWORK_INFRA",
            "FREE_KEY",
            false,
            "approved",
            "DAILY",
            true,
        ),
        (
            "CLOUDSCENE",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "DATACENTER_MAP",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "DATACENTERS_COM",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "DVREF",
            "AMATEUR",
            "FREE_APPROVAL",
            false,
            "approved",
            "HOURLY",
            false,
        ),
        (
            "EDF_DC_BENCHMARKS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            false,
        ),
        (
            "EFIS",
            "SPECTRUM",
            "FREE_NO_KEY",
            true,
            "pending",
            "MONTHLY",
            false,
        ),
        (
            "EMODNET_BATHY",
            "MARITIME",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "EMODNET_HA",
            "MARITIME",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "EMODNET_HABITATS",
            "MARITIME",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "ENTSOE_TRANSPARENCY",
            "NETWORK_INFRA",
            "FREE_ACCOUNT",
            false,
            "approved",
            "YEARLY",
            false,
        ),
        (
            "EU_BROADBAND_COVERAGE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "EU_DESI_DIGITAL_DECADE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "EU_EED_DC_REPORTING",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "YEARLY",
            false,
        ),
        (
            "EU_NATIONAL_COVERAGE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "EUROSTAT_GISCO",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "FACILITY_ENERGY_PUBLIC",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "FCC_FSS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            false,
        ),
        (
            "FCC_SUBMARINE_LANDING_LICENSES",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "FIBERLOCATOR",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "FM_POLAND",
            "LIVE_RF",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "GEONAMES",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "GFW",
            "MARITIME",
            "FREE_ACCOUNT",
            false,
            "pending",
            "DAILY",
            false,
        ),
        (
            "GHSL_UCDB",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "GIOS",
            "ENVIRONMENT",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "GLOBAL_ENERGY_MONITOR",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "approved",
            "YEARLY",
            false,
        ),
        (
            "GLOBAL_SOLAR_ATLAS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "GLOBAL_WIND_ATLAS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "GREENCALCULUS_PUE_WUE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            false,
        ),
        (
            "GSM",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "HELCOM_CABLES",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "ICES_DATA",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "INFRAPEDIA",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "IODA",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "ISOC_PULSE",
            "NETWORK_INFRA",
            "FREE_KEY",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "IT_AGCOM_COVERAGE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            false,
        ),
        (
            "ITU_BBMAPS",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "ITU_DATAHUB_BANDWIDTH",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "ITU_SNS",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "IX_F_IXPDB",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "IXP_TRAFFIC_OPTIONAL",
            "NETWORK_INFRA",
            "FREE_KEY",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "KRRIT",
            "EXTERNAL_STATIC",
            "NO_API",
            true,
            "pending",
            "ARCHIVAL",
            false,
        ),
        (
            "LIGHTSOURCE",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "LORAWAN",
            "MESH_LORA",
            "FREE_NO_KEY",
            true,
            "pending",
            "LIVE",
            false,
        ),
        (
            "M17",
            "AMATEUR",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "MARINE_REGIONS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "MESHCORE",
            "MESH_LORA",
            "FREE_NO_KEY",
            true,
            "pending",
            "LIVE",
            false,
        ),
        (
            "MESHTASTIC",
            "MESH_LORA",
            "FREE_NO_KEY",
            true,
            "pending",
            "LIVE",
            true,
        ),
        (
            "MLAB_NDT",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "NATURAL_EARTH",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "NLR_ESIF_BENCHMARKS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "NOAA_SWPC",
            "ENVIRONMENT",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "OFCOM_CONNECTED_NATIONS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "OOKLA_OPEN",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "OONI",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            true,
        ),
        (
            "OPENAIP",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "pending",
            "DAILY",
            false,
        ),
        (
            "OPENCELLID",
            "CELLULAR",
            "FREE_ACCOUNT",
            false,
            "approved",
            "DAILY",
            true,
        ),
        (
            "OPEN_FIBRE_DATA",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "OSM",
            "GEOSPATIAL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "OSPAR_ODIMS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "OURAIRPORTS",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "PCH_IXP_DIRECTORY",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "PEERINGDB",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "PKP",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "PWP",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "PZK",
            "AMATEUR",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "RADIOID",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "RADIOLINK",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "REGISTRY",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "REPEATERBOOK",
            "EXTERNAL_STATIC",
            "FREE_APPROVAL",
            true,
            "approved",
            "MANUAL",
            true,
        ),
        (
            "RIPE_ATLAS",
            "GEOSPATIAL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "RIPE_RIS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "WEEKLY",
            false,
        ),
        (
            "RIPESTAT",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "DAILY",
            false,
        ),
        (
            "ROUTEVIEWS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "RPKI_RIPE",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "RRL",
            "UKE_PL",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "RTR_BROADBAND_ATLAS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "QUARTERLY",
            true,
        ),
        (
            "SATNOGS",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "DAILY",
            true,
        ),
        (
            "SIPAM",
            "MARITIME",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            true,
        ),
        (
            "SONDEHUB",
            "LIVE_RF",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "SUBMARINE_NETWORKS",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "TELEGEOGRAPHY",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "TOPOLOGY_ZOO",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "UKE_DAB",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            true,
        ),
        (
            "UKE_DVB",
            "EXTERNAL_STATIC",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            true,
        ),
        (
            "UKE_HOTSPOTS",
            "UKE_OPEN_DATA",
            "FREE_NO_KEY",
            true,
            "approved",
            "ARCHIVAL",
            true,
        ),
        (
            "UKE_NUMBERING",
            "UKE_OPEN_DATA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "UKE_SIIB_BROADBAND",
            "UKE_OPEN_DATA",
            "FREE_NO_KEY",
            true,
            "approved",
            "ARCHIVAL",
            true,
        ),
        (
            "UKE_TELECOM_OPERATORS",
            "UKE_OPEN_DATA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "UKE_UNLICENSED_EQUIPMENT",
            "UKE_OPEN_DATA",
            "FREE_NO_KEY",
            true,
            "approved",
            "MONTHLY",
            true,
        ),
        (
            "UNEP_MAP",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "UNKNOWN",
            false,
        ),
        (
            "VETRO_FIBERMAP",
            "NETWORK_INFRA",
            "FREE_APPROVAL",
            false,
            "pending",
            "UNKNOWN",
            false,
        ),
        (
            "WEBSDR",
            "LIVE_RF",
            "FREE_NO_KEY",
            true,
            "approved",
            "LIVE",
            true,
        ),
        (
            "WIKIDATA",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "WEEKLY",
            true,
        ),
        (
            "WORLD_BANK_BANDWIDTH",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "WRI_AQUEDUCT",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
        (
            "WRI_POWER_PLANTS",
            "NETWORK_INFRA",
            "FREE_NO_KEY",
            true,
            "approved",
            "YEARLY",
            true,
        ),
    ];

    assert_eq!(
        rows.len(),
        expected.len(),
        "one hundred sixteen source rows are seeded"
    );
    for (row, expected) in rows.iter().zip(expected) {
        assert_eq!(
            (
                row.0.as_str(),
                row.1.as_str(),
                row.2.as_str(),
                row.3,
                row.4.as_str(),
                row.5.as_str(),
                row.6
            ),
            expected,
            "seeded source metadata drift"
        );
    }

    let uke: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'UKE_PL'")
            .fetch_one(&pool)
            .await
            .expect("UKE source count");
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'LIVE_RF'")
            .fetch_one(&pool)
            .await
            .expect("live source count");
    assert_eq!(uke, 10, "ten UKE sources are seeded");
    assert_eq!(live, 5, "five live sources are seeded");
    let geospatial: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'GEOSPATIAL'")
            .fetch_one(&pool)
            .await
            .expect("geospatial source count");
    assert_eq!(
        geospatial, 2,
        "the OSM and RIPE Atlas geospatial sources are seeded"
    );
    let network_infra: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'NETWORK_INFRA'")
            .fetch_one(&pool)
            .await
            .expect("network infrastructure source count");
    assert_eq!(
        network_infra, 67,
        "PeeringDB plus the Wave 7 network infrastructure and ITU DataHub sources are seeded"
    );
    let amateur: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'AMATEUR'")
            .fetch_one(&pool)
            .await
            .expect("amateur source count");
    assert_eq!(amateur, 5, "five amateur sources are seeded");
    let maritime: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'MARITIME'")
            .fetch_one(&pool)
            .await
            .expect("maritime source count");
    assert_eq!(maritime, 5, "five maritime sources are seeded");
    let spectrum: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'SPECTRUM'")
            .fetch_one(&pool)
            .await
            .expect("spectrum source count");
    assert_eq!(spectrum, 1, "one spectrum source is seeded");
    let cellular: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'CELLULAR'")
            .fetch_one(&pool)
            .await
            .expect("cellular source count");
    assert_eq!(cellular, 1, "one cellular source is seeded");
    let derived: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'DERIVED'")
            .fetch_one(&pool)
            .await
            .expect("derived source count");
    assert_eq!(derived, 1, "one derived BTS source is seeded");
    let derived_workers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE category = 'DERIVED'")
            .fetch_one(&pool)
            .await
            .expect("derived worker count");
    assert_eq!(derived_workers, 1, "one derived BTS worker is seeded");

    #[allow(clippy::type_complexity)]
    let osm_source: (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT category, license, attribution, bulk_source_url,
                refresh_interval_secs, daily_budget, stale_after_secs,
                confidence, acquisition_mode
         FROM source_catalog WHERE key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .expect("OSM source metadata");
    assert_eq!(osm_source.0, "GEOSPATIAL");
    assert_eq!(osm_source.1.as_deref(), Some("ODbL-1.0"));
    assert_eq!(
        osm_source.2.as_deref(),
        Some("© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)")
    );
    assert_eq!(
        osm_source.3.as_deref(),
        Some("https://overpass-api.de/api/interpreter")
    );
    assert_eq!(osm_source.4, Some(3_600), "hourly retry interval");
    assert_eq!(osm_source.5, Some(50), "daily run budget");
    assert_eq!(osm_source.6, Some(1_209_600), "14-day stale threshold");
    assert_eq!(osm_source.7, "MEDIUM");
    assert_eq!(osm_source.8, "AUTO_BULK");

    let osm_worker: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT source_key, endpoint, schedule
         FROM worker_catalog WHERE worker = 'osm-overpass-worker'",
    )
    .fetch_one(&pool)
    .await
    .expect("OSM worker metadata");
    assert_eq!(osm_worker.0, "OSM");
    assert_eq!(
        osm_worker.1.as_deref(),
        Some("https://overpass-api.de/api/interpreter")
    );
    assert_eq!(osm_worker.2.as_deref(), Some("604800s"));

    let counts: (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT \
             (SELECT count(*) FROM external_sites), \
             (SELECT count(*) FROM external_site_channels), \
             (SELECT count(*) FROM external_operators), \
             (SELECT count(*) FROM callsign_directory), \
             (SELECT count(*) FROM manual_imports), \
             (SELECT count(*) FROM external_equipment), \
             (SELECT count(*) FROM external_equipment_stations), \
             (SELECT count(*) FROM numbering_plans), \
             (SELECT count(*) FROM broadband_sites), \
             (SELECT count(*) FROM external_maritime_features), \
             (SELECT count(*) FROM external_bathymetry_contours), \
             (SELECT count(*) FROM external_seabed_habitats)",
    )
    .fetch_one(&pool)
    .await
    .expect("external table counts");

    assert_eq!(
        counts,
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        "Phase B external data, manual_imports, and maritime tables must start empty after migrations"
    );

    let atlas_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe")
        .fetch_one(&pool)
        .await
        .expect("Atlas probe count");
    assert_eq!(
        atlas_rows, 0,
        "the Atlas probe table must start empty after migrations"
    );

    let cell_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM cell_sites")
        .fetch_one(&pool)
        .await
        .expect("cell-site count");
    assert_eq!(
        cell_rows, 0,
        "the OpenCelliD cell-site table must start empty after migrations"
    );

    #[allow(clippy::type_complexity)]
    let opencellid_source: (
        String,
        String,
        String,
        String,
        bool,
        bool,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        String,
    ) = sqlx::query_as(
        "SELECT category, license, attribution, auth_mode, enabled, key_free,
                api_key_env, refresh_interval_secs, daily_budget,
                stale_after_secs, confidence
         FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("OpenCelliD source metadata");
    assert_eq!(opencellid_source.0, "CELLULAR");
    assert_eq!(opencellid_source.1, "CC BY-SA 4.0");
    assert_eq!(
        opencellid_source.2,
        "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID."
    );
    assert_eq!(opencellid_source.3, "FREE_ACCOUNT");
    assert!(opencellid_source.4);
    assert!(!opencellid_source.5);
    assert_eq!(opencellid_source.6.as_deref(), Some("OPENCELLID_API_KEY"));
    assert_eq!(opencellid_source.7, Some(3_600));
    assert_eq!(opencellid_source.8, Some(2));
    assert_eq!(opencellid_source.9, Some(172_800));
    assert_eq!(opencellid_source.10, "MEDIUM");

    let opencellid_worker: (String, Option<String>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT source_key, endpoint, schedule, secret_env_prefix
             FROM worker_catalog WHERE worker = 'opencellid'",
        )
        .fetch_one(&pool)
        .await
        .expect("OpenCelliD worker metadata");
    assert_eq!(opencellid_worker.0, "OPENCELLID");
    assert_eq!(
        opencellid_worker.1.as_deref(),
        Some("https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz")
    );
    assert_eq!(opencellid_worker.2.as_deref(), Some("86400s"));
    assert_eq!(opencellid_worker.3.as_deref(), Some("OPENCELLID_"));

    let aviation_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT \
             (SELECT count(*) FROM external_airports), \
             (SELECT count(*) FROM external_runways), \
             (SELECT count(*) FROM external_navaids), \
             (SELECT count(*) FROM external_airport_frequencies), \
             (SELECT count(*) FROM external_airspaces)",
    )
    .fetch_one(&pool)
    .await
    .expect("aviation table counts");

    assert_eq!(
        aviation_counts,
        (0, 0, 0, 0, 0),
        "aviation tables must start empty after migrations"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_list_defaults_to_category_priority_worker_and_shows_not_yet_run(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DEFAULT,
        "workers-default-admin",
        "workers default password",
    )
    .await;

    sqlx::query(
        "INSERT INTO worker_catalog
             (worker, category, data_category, worker_kind, fetch_mode,
              deployment_kind, health_mode, priority, enabled)
         VALUES
             ('derived-a', 'DERIVED', 'ANALYTICS', 'DERIVED', 'COMPUTE',
              'scheduled_task', 'interval', 10, false),
             ('future-b', 'GEOSPATIAL', 'GEOSPATIAL', 'BATCH_INGEST', 'HTTP_CSV',
              'scheduled_task', 'interval', 5, false)",
    )
    .execute(&state.db)
    .await
    .expect("extra catalog rows");

    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES
             ('legacy-worker', 'OK', 60, now() - interval '1 minute',
              now() - interval '30 seconds', now() - interval '30 seconds',
              NULL, 12, 3)",
    )
    .execute(&state.db)
    .await
    .expect("heartbeat-only worker");

    let response = get(&app, "/api/v1/admin/workers", &jar, IP_DEFAULT).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );

    let body = body_json(response).await;
    assert_eq!(
        names(&body),
        vec![
            "allstar-nodes",
            "brandmeister-talkgroups",
            "dvref-ysf",
            "m17-reflectors",
            "pzk-repeaters",
            "uke-dab-worker",
            "uke-dvb-worker",
            "opencellid",
            "derived-a",
            "bts-matcher",
            "gios-air-quality",
            "noaa-swpc-worker",
            "radioid",
            "repeaterbook",
            "ourairports-worker",
            "openaip-worker",
            "celestrak-worker",
            "satnogs-worker",
            "future-b",
            "osm-overpass-worker",
            "c13-atlas",
            "aprs",
            "brandmeister",
            "fm-poland",
            "sondehub",
            "web-sdr",
            "sipam-maritime",
            "emodnet-bathymetry",
            "emodnet-seabed-habitats",
            "emodnet-human-activities",
            "gfw-fishing",
            "lorawan-gateways",
            "meshcore",
            "meshtastic",
            "c13-peeringdb",
            "geonames-cities-europe",
            "osm-network-routes",
            "emodnet-ha-cables",
            "cloudflare-radar",
            "network-history-snapshot",
            "worldbank-bandwidth",
            "efis-spectrum",
            "uke-hotspots-worker",
            "uke-telecom-operators-worker",
            "uke-unlicensed-equipment-worker",
            "uke-siib-broadband-worker",
            "uke-numbering-worker",
            "legacy-worker"
        ],
        "default order is category ASC, priority ASC, worker ASC"
    );

    let brandmeister = worker(&body, "brandmeister");
    assert_eq!(brandmeister["source_key"], "BRANDMEISTER");
    assert_eq!(brandmeister["source_name"], "BrandMeister");
    assert_eq!(brandmeister["category"], "LIVE_RF");
    assert_eq!(brandmeister["data_category"], "LIVE_NODES");
    assert_eq!(brandmeister["worker_kind"], "LIVE_POLL");
    assert_eq!(brandmeister["fetch_mode"], "HTTP_JSON");
    assert_eq!(brandmeister["deployment_kind"], "service");
    assert_eq!(brandmeister["health_mode"], "interval");
    assert_eq!(brandmeister["schedule"], "900s");
    assert_eq!(brandmeister["priority"], 100);
    assert_eq!(brandmeister["enabled"], true);
    assert_eq!(brandmeister["needs_network"], true);
    assert_eq!(brandmeister["needs_secrets"], false);
    assert_eq!(brandmeister["retention_days"], 90);
    assert_eq!(brandmeister["status"], "UNKNOWN");
    assert_eq!(brandmeister["expected_interval_secs"], 0);
    assert_eq!(brandmeister["has_run"], false);
    assert_eq!(brandmeister["has_catalog"], true);
    assert!(brandmeister["last_started_at"].is_null());
    assert!(brandmeister["last_finished_at"].is_null());
    assert!(brandmeister["last_success_at"].is_null());
    assert!(brandmeister["last_error"].is_null());
    assert!(brandmeister["age_seconds"].is_null());
    assert!(brandmeister["healthy"].is_null());
    assert!(
        brandmeister.get("api_key_env").is_none(),
        "source env column names are not part of the worker response"
    );

    let legacy = worker(&body, "legacy-worker");
    assert_eq!(legacy["category"], "UNCATEGORIZED");
    assert_eq!(legacy["data_category"], "UNCATEGORIZED");
    assert_eq!(legacy["worker_kind"], "UNKNOWN");
    assert_eq!(legacy["fetch_mode"], "UNKNOWN");
    assert_eq!(legacy["deployment_kind"], "UNKNOWN");
    assert_eq!(legacy["health_mode"], "UNKNOWN");
    assert_eq!(legacy["enabled"], false);
    assert_eq!(legacy["priority"], 100);
    assert_eq!(legacy["has_run"], true);
    assert_eq!(legacy["has_catalog"], false);
    assert_eq!(legacy["status"], "OK");
    assert_eq!(legacy["expected_interval_secs"], 60);
    assert_eq!(legacy["items_seen"], 12);
    assert_eq!(legacy["items_changed"], 3);
    assert_eq!(legacy["healthy"], true);
    assert!(legacy["source_key"].is_null());
    assert!(legacy["source_name"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_list_derives_health_for_heartbeats_without_catalog(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HEALTH,
        "workers-health-admin",
        "workers health password",
    )
    .await;

    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES
             ('health-ok', 'OK', 60, now() - interval '1 minute',
              now() - interval '30 seconds', now() - interval '30 seconds', NULL, 120, 4),
             ('health-degraded', 'DEGRADED', 60, now() - interval '1 minute',
              now() - interval '45 seconds', now() - interval '30 seconds', NULL, 8, 2),
             ('health-failed-first', 'FAILED', NULL, now() - interval '2 minutes',
              now() - interval '1 minute', NULL, 'invalid token', 0, 0),
             ('health-no-interval', 'OK', NULL, now() - interval '2 minutes',
              now() - interval '1 minute', now() - interval '30 seconds', NULL, 3, 1),
             ('health-running-first', 'RUNNING', 60, now() - interval '1 minute',
              NULL, NULL, NULL, 0, 0),
             ('health-failed', 'FAILED', 60, now() - interval '10 minutes',
              now() - interval '9 minutes', now() - interval '10 minutes',
              'connection refused', 7, 0),
             ('health-unknown-first', 'UNKNOWN', 120, now() - interval '1 minute',
              NULL, NULL, NULL, 0, 0),
             ('health-skipped-first', 'SKIPPED', 60, now() - interval '1 minute',
              now() - interval '30 seconds', NULL, NULL, 0, 0),
             ('health-stale', 'OK', 60, now() - interval '31 minutes',
              now() - interval '30 minutes', now() - interval '30 minutes', NULL, 10, 1),
             ('health-unknown', 'UNKNOWN', NULL, NULL, NULL, NULL, NULL, 0, 0),
             ('health-zero', 'OK', 0, now() - interval '2 minutes',
              now() - interval '1 minute', now() - interval '30 seconds', NULL, 5, 1)",
    )
    .execute(&state.db)
    .await
    .expect("health heartbeats");

    let response = get(&app, "/api/v1/admin/workers?q=health-", &jar, IP_HEALTH).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    let ok = worker(&body, "health-ok");
    assert_eq!(ok["status"], "OK");
    assert_eq!(ok["category"], "UNCATEGORIZED");
    assert_eq!(ok["has_run"], true);
    assert_eq!(ok["has_catalog"], false);
    assert_eq!(ok["expected_interval_secs"], 60);
    assert_eq!(ok["items_seen"], 120);
    assert_eq!(ok["items_changed"], 4);
    let age = ok["age_seconds"].as_i64().expect("age_seconds");
    assert!((20..=120).contains(&age), "unexpected age_seconds: {age}");
    assert_eq!(ok["healthy"], true);

    // A recent success is fresh regardless of status, matching the health loop.
    let degraded = worker(&body, "health-degraded");
    assert_eq!(degraded["status"], "DEGRADED");
    assert_eq!(degraded["healthy"], true);

    // A failed first run is unhealthy even without a declared cadence.
    let failed_first = worker(&body, "health-failed-first");
    assert_eq!(failed_first["status"], "FAILED");
    assert_eq!(failed_first["expected_interval_secs"], 0);
    assert!(failed_first["last_success_at"].is_null());
    assert!(failed_first["age_seconds"].is_null());
    assert_eq!(failed_first["healthy"], false);
    assert_eq!(failed_first["last_error"], "invalid token");

    // A success with no declared cadence has unknown health.
    let no_interval = worker(&body, "health-no-interval");
    assert_eq!(no_interval["expected_interval_secs"], 0);
    assert!(no_interval["age_seconds"].as_i64().is_some());
    assert_eq!(no_interval["healthy"], Value::Null);

    // A first run that has not succeeded yet is unknown, not unhealthy.
    let running_first = worker(&body, "health-running-first");
    assert_eq!(running_first["status"], "RUNNING");
    assert!(running_first["last_success_at"].is_null());
    assert_eq!(running_first["healthy"], Value::Null);

    let failed = worker(&body, "health-failed");
    assert_eq!(failed["status"], "FAILED");
    assert!(failed["age_seconds"].as_i64().is_some_and(|age| age >= 600));
    assert_eq!(failed["healthy"], false);

    let unknown_first = worker(&body, "health-unknown-first");
    assert_eq!(unknown_first["status"], "UNKNOWN");
    assert_eq!(unknown_first["expected_interval_secs"], 120);
    assert_eq!(unknown_first["healthy"], Value::Null);

    let skipped_first = worker(&body, "health-skipped-first");
    assert_eq!(skipped_first["status"], "SKIPPED");
    assert_eq!(skipped_first["expected_interval_secs"], 60);
    assert!(skipped_first["last_success_at"].is_null());
    assert!(skipped_first["last_error"].is_null());
    assert_eq!(
        skipped_first["healthy"],
        Value::Null,
        "a skipped first run is unknown, not unhealthy"
    );

    let stale = worker(&body, "health-stale");
    assert_eq!(stale["healthy"], false, "a stale success is unhealthy");

    let unknown = worker(&body, "health-unknown");
    assert_eq!(unknown["expected_interval_secs"], 0);
    assert!(unknown["last_success_at"].is_null());
    assert_eq!(unknown["healthy"], Value::Null);

    // A non-positive declared cadence is unknown, not healthy.
    let zero = worker(&body, "health-zero");
    assert_eq!(zero["expected_interval_secs"], 0);
    assert!(zero["age_seconds"].as_i64().is_some());
    assert_eq!(zero["healthy"], Value::Null);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_list_filters_and_rejects_invalid_values(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "workers-filter-admin",
        "workers filter password",
    )
    .await;

    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES
             ('brandmeister', 'OK', 900, now() - interval '1 minute',
              now() - interval '30 seconds', now() - interval '30 seconds',
              NULL, 10, 1),
             ('legacy-worker', 'FAILED', 60, now() - interval '2 minutes',
              now() - interval '1 minute', NULL, 'upstream down', 0, 0)",
    )
    .execute(&state.db)
    .await
    .expect("heartbeats");

    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=LIVE_RF")
            .await
            .len(),
        5
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=BROADCAST").await,
        vec!["uke-dab-worker", "uke-dvb-worker"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=AMATEUR").await,
        vec![
            "allstar-nodes",
            "brandmeister-talkgroups",
            "dvref-ysf",
            "m17-reflectors",
            "pzk-repeaters"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=AMATEUR").await,
        vec![
            "allstar-nodes",
            "brandmeister-talkgroups",
            "dvref-ysf",
            "m17-reflectors",
            "pzk-repeaters"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=MARITIME").await,
        vec![
            "sipam-maritime",
            "emodnet-bathymetry",
            "emodnet-seabed-habitats",
            "emodnet-human-activities",
            "gfw-fishing"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=MARITIME").await,
        vec![
            "sipam-maritime",
            "emodnet-bathymetry",
            "emodnet-seabed-habitats",
            "emodnet-human-activities",
            "gfw-fishing"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=SPECTRUM").await,
        vec!["efis-spectrum"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=NETWORK_INFRA").await,
        vec![
            "c13-peeringdb",
            "geonames-cities-europe",
            "osm-network-routes",
            "emodnet-ha-cables",
            "cloudflare-radar",
            "network-history-snapshot",
            "worldbank-bandwidth"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=NETWORK_FACILITIES").await,
        vec!["c13-peeringdb"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=CELLULAR").await,
        vec!["opencellid"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=CELL_SITES").await,
        vec!["opencellid"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=UNCATEGORIZED").await,
        vec!["legacy-worker"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=LIVE_AIRCRAFT").await,
        vec!["sondehub"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "data_category=OPERATORS").await,
        vec!["uke-telecom-operators-worker"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "kind=LIVE_STREAM").await,
        vec!["aprs", "sondehub"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "status=OK").await,
        vec!["brandmeister"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "status=FAILED").await,
        vec!["legacy-worker"]
    );
    assert!(
        list_names(&app, &jar, IP_FILTERS, "status=SKIPPED")
            .await
            .is_empty()
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "status=UNKNOWN").await,
        vec![
            "allstar-nodes",
            "brandmeister-talkgroups",
            "dvref-ysf",
            "m17-reflectors",
            "pzk-repeaters",
            "uke-dab-worker",
            "uke-dvb-worker",
            "opencellid",
            "bts-matcher",
            "gios-air-quality",
            "noaa-swpc-worker",
            "radioid",
            "repeaterbook",
            "ourairports-worker",
            "openaip-worker",
            "celestrak-worker",
            "satnogs-worker",
            "osm-overpass-worker",
            "c13-atlas",
            "aprs",
            "fm-poland",
            "sondehub",
            "web-sdr",
            "sipam-maritime",
            "emodnet-bathymetry",
            "emodnet-seabed-habitats",
            "emodnet-human-activities",
            "gfw-fishing",
            "lorawan-gateways",
            "meshcore",
            "meshtastic",
            "c13-peeringdb",
            "geonames-cities-europe",
            "osm-network-routes",
            "emodnet-ha-cables",
            "cloudflare-radar",
            "network-history-snapshot",
            "worldbank-bandwidth",
            "efis-spectrum",
            "uke-hotspots-worker",
            "uke-telecom-operators-worker",
            "uke-unlicensed-equipment-worker",
            "uke-siib-broadband-worker",
            "uke-numbering-worker"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "enabled=false").await,
        vec![
            "dvref-ysf",
            "openaip-worker",
            "aprs",
            "gfw-fishing",
            "lorawan-gateways",
            "meshcore",
            "worldbank-bandwidth",
            "efis-spectrum",
            "legacy-worker"
        ]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "enabled=true")
            .await
            .len(),
        37
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "q=brand").await,
        vec!["brandmeister-talkgroups", "brandmeister"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "q=WebSDR").await,
        vec!["web-sdr"],
        "q searches the source name"
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "q=fm-pol").await,
        vec!["fm-poland"]
    );
    assert_eq!(
        list_names(&app, &jar, IP_FILTERS, "category=LIVE_RF&kind=LIVE_POLL").await,
        vec!["brandmeister", "fm-poland"]
    );
    assert!(
        list_names(&app, &jar, IP_FILTERS, "q=does-not-exist")
            .await
            .is_empty()
    );

    for query in [
        "category=NOPE",
        "data_category=NOPE",
        "kind=NOPE",
        "status=NOPE",
        "sort=NOPE",
        "order=NOPE",
        "enabled=maybe",
    ] {
        assert_bad_request(&app, &jar, IP_FILTERS, query).await;
    }

    let response = get(
        &app,
        "/api/v1/admin/workers?enabled=maybe",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
    assert_eq!(body["error"]["message"], "enabled must be true or false");

    let response = get(&app, "/api/v1/admin/workers?order=desc", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
    assert_eq!(body["error"]["message"], "order requires sort");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_list_sorts_each_field_in_both_directions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORTS,
        "workers-sort-admin",
        "workers sort password",
    )
    .await;

    sqlx::query(
        "INSERT INTO worker_catalog
             (worker, category, data_category, worker_kind, fetch_mode,
              deployment_kind, health_mode, priority, enabled)
         VALUES
             ('sort-a', 'LIVE_RF', 'STATIONS', 'BATCH_INGEST', 'HTTP_CSV',
              'scheduled_task', 'interval', 30, true),
             ('sort-b', 'DERIVED', 'ANALYTICS', 'DERIVED', 'COMPUTE',
              'scheduled_task', 'interval', 10, false),
             ('sort-c', 'GEOSPATIAL', 'GEOSPATIAL', 'EXPORT', 'COMPUTE',
              'scheduled_task', 'interval', 20, true),
             ('sort-d', 'LIVE_RF', 'LIVE_NODES', 'LIVE_POLL', 'HTTP_JSON',
              'service', 'interval', 5, true)",
    )
    .execute(&state.db)
    .await
    .expect("sort workers");

    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES
             ('sort-a', 'OK', 300, now() - interval '10 minutes',
              now() - interval '10 minutes', now() - interval '10 minutes', NULL, 5, 1),
             ('sort-b', 'FAILED', 120, now() - interval '10 minutes',
              now() - interval '9 minutes', NULL, 'failed', 50, 0),
             ('sort-c', 'DEGRADED', 60, now() - interval '2 minutes',
              now() - interval '1 minute', now() - interval '1 minute', NULL, 7, 2)",
    )
    .execute(&state.db)
    .await
    .expect("sort heartbeats");

    let cases = [
        (
            "sort=worker&order=asc",
            vec!["sort-a", "sort-b", "sort-c", "sort-d"],
        ),
        (
            "sort=worker&order=desc",
            vec!["sort-d", "sort-c", "sort-b", "sort-a"],
        ),
        (
            "sort=category&order=asc",
            vec!["sort-b", "sort-c", "sort-a", "sort-d"],
        ),
        (
            "sort=category&order=desc",
            vec!["sort-a", "sort-d", "sort-c", "sort-b"],
        ),
        (
            "sort=data_category&order=asc",
            vec!["sort-b", "sort-c", "sort-d", "sort-a"],
        ),
        (
            "sort=data_category&order=desc",
            vec!["sort-a", "sort-d", "sort-c", "sort-b"],
        ),
        (
            "sort=kind&order=asc",
            vec!["sort-a", "sort-b", "sort-c", "sort-d"],
        ),
        (
            "sort=kind&order=desc",
            vec!["sort-d", "sort-c", "sort-b", "sort-a"],
        ),
        (
            "sort=status&order=asc",
            vec!["sort-c", "sort-b", "sort-a", "sort-d"],
        ),
        (
            "sort=status&order=desc",
            vec!["sort-d", "sort-a", "sort-b", "sort-c"],
        ),
        (
            "sort=last_success_at&order=asc",
            vec!["sort-a", "sort-c", "sort-b", "sort-d"],
        ),
        (
            "sort=last_success_at&order=desc",
            vec!["sort-c", "sort-a", "sort-b", "sort-d"],
        ),
        (
            "sort=items_seen&order=asc",
            vec!["sort-d", "sort-a", "sort-c", "sort-b"],
        ),
        (
            "sort=items_seen&order=desc",
            vec!["sort-b", "sort-c", "sort-a", "sort-d"],
        ),
        (
            "sort=priority&order=asc",
            vec!["sort-d", "sort-b", "sort-c", "sort-a"],
        ),
        (
            "sort=priority&order=desc",
            vec!["sort-a", "sort-c", "sort-b", "sort-d"],
        ),
        // sort-d has no heartbeat, so both coalesce to zero.
        (
            "sort=expected_interval_secs&order=asc",
            vec!["sort-d", "sort-c", "sort-b", "sort-a"],
        ),
        (
            "sort=expected_interval_secs&order=desc",
            vec!["sort-a", "sort-b", "sort-c", "sort-d"],
        ),
        (
            "sort=items_changed&order=asc",
            vec!["sort-b", "sort-d", "sort-a", "sort-c"],
        ),
        (
            "sort=items_changed&order=desc",
            vec!["sort-c", "sort-a", "sort-b", "sort-d"],
        ),
        // Default category/priority/worker order within the sort- subset.
        ("", vec!["sort-b", "sort-c", "sort-d", "sort-a"]),
    ];

    for (query, expected) in cases {
        let uri = if query.is_empty() {
            "q=sort-".to_string()
        } else {
            format!("q=sort-&{query}")
        };
        assert_eq!(
            list_names(&app, &jar, IP_SORTS, &uri).await,
            expected,
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_detail_returns_newest_runs_and_redacts_endpoint(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "workers-detail-admin",
        "workers detail password",
    )
    .await;

    let endpoint = "https://alice:s3cret@api.example.test/feed\
                    ?token=secret-token&band=2m&key=secret-key";
    sqlx::query(
        "INSERT INTO worker_catalog
             (worker, source_key, category, data_category, worker_kind, fetch_mode,
              deployment_kind, health_mode, endpoint, schedule, priority, enabled,
              needs_network, needs_secrets, secret_env_prefix, retention_days)
         VALUES
             ('detail-worker', 'RRL', 'UKE_PL', 'STATIONS', 'BATCH_INGEST',
              'HTTP_JSON', 'scheduled_task', 'interval', $1, 'daily', 10, true,
              true, true, 'RRL_', 30)",
    )
    .bind(endpoint)
    .execute(&state.db)
    .await
    .expect("detail worker");

    sqlx::query(
        "INSERT INTO worker_runs
             (worker, started_at, finished_at, status, items_seen, items_changed, error)
         SELECT 'detail-worker',
                now() - (g || ' minutes')::interval,
                now() - (g || ' minutes')::interval + interval '10 seconds',
                CASE WHEN g = 1 THEN 'FAILED' ELSE 'OK' END,
                g, g / 2,
                CASE WHEN g = 1 THEN 'run failed' ELSE NULL END
         FROM generate_series(1, 25) AS g",
    )
    .execute(&state.db)
    .await
    .expect("worker runs");

    let response = get(&app, "/api/v1/admin/workers/detail-worker", &jar, IP_DETAIL).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    let summary = &body["worker"];
    assert_eq!(summary["worker"], "detail-worker");
    assert_eq!(summary["source_key"], "RRL");
    assert_eq!(summary["source_name"], "RRL registry");
    assert_eq!(summary["category"], "UKE_PL");
    assert_eq!(summary["endpoint"], "https://api.example.test/feed?band=2m");
    assert_eq!(summary["secret_env_prefix"], "RRL_");
    assert_eq!(summary["retention_days"], 30);
    assert_eq!(summary["has_run"], false);
    assert_eq!(summary["has_catalog"], true);

    let runs = body["runs"].as_array().expect("runs array");
    assert_eq!(runs.len(), 20, "detail returns the 20 newest runs");
    assert_eq!(runs[0]["status"], "FAILED");
    assert_eq!(runs[0]["items_seen"], 1);
    assert_eq!(runs[0]["error"], "run failed");
    assert_eq!(runs[19]["items_seen"], 20);
    assert!(runs[19]["finished_at"].is_string());

    let raw = body.to_string();
    for secret in [
        "alice",
        "s3cret",
        "secret-token",
        "secret-key",
        "token=",
        "key=",
    ] {
        assert!(!raw.contains(secret), "response leaked {secret}: {raw}");
    }

    let response = get(&app, "/api/v1/admin/workers/nope", &jar, IP_DETAIL).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(body_json(response).await["error"]["code"], "not_found");

    // A heartbeat-only worker is still addressable and has no run history.
    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES ('legacy-worker', 'OK', 60, now(), now(), now(), NULL, 1, 0)",
    )
    .execute(&state.db)
    .await
    .expect("legacy heartbeat");

    let response = get(&app, "/api/v1/admin/workers/legacy-worker", &jar, IP_DETAIL).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["worker"]["category"], "UNCATEGORIZED");
    assert_eq!(body["worker"]["has_run"], true);
    assert_eq!(body["worker"]["has_catalog"], false);
    assert!(body["runs"].as_array().expect("runs").is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_patch_requires_admin_csrf_and_an_existing_worker(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PATCH_ADMIN,
        "workers-patch-admin",
        "workers patch password",
    )
    .await;

    seed_user(
        &state.db,
        "workers-patch-user",
        "workers patch user password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        IP_PATCH_USER,
        "workers-patch-user",
        "workers patch user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/brandmeister",
        &user_jar,
        IP_PATCH_USER,
        json!({"enabled": false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/brandmeister",
        &CookieJar::default(),
        IP_PATCH_ANON,
        json!({"enabled": false}),
    )
    .await;
    assert!(
        matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "anonymous patch must be rejected"
    );

    // Admin without the CSRF header must fail before touching the database.
    let response = send(
        &app,
        request(
            Method::PATCH,
            "/api/v1/admin/workers/brandmeister",
            IP_PATCH_ADMIN,
            &admin_jar,
            false,
            Some(json!({"enabled": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/nope",
        &admin_jar,
        IP_PATCH_ADMIN,
        json!({"enabled": false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/brandmeister",
        &admin_jar,
        IP_PATCH_ADMIN,
        json!({"enabled": false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["worker"], "brandmeister");
    assert_eq!(body["enabled"], false);
    assert_eq!(body["has_run"], false);
    assert_eq!(body["has_catalog"], true);

    let stored: bool =
        sqlx::query_scalar("SELECT enabled FROM worker_catalog WHERE worker = 'brandmeister'")
            .fetch_one(&state.db)
            .await
            .expect("stored enabled");
    assert!(!stored);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/brandmeister",
        &admin_jar,
        IP_PATCH_ADMIN,
        json!({"enabled": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_patch_enforces_source_license_on_enable(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PATCH_LICENSE,
        "workers-license-admin",
        "workers license password",
    )
    .await;

    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, enabled, auth_mode, key_free, license_status,
              data_freshness)
         VALUES
             ('LICENSE_REJECTED', 'Rejected source', 'EXTERNAL_STATIC', false,
              'PAID', true, 'rejected', 'UNKNOWN')",
    )
    .execute(&state.db)
    .await
    .expect("rejected source");

    sqlx::query(
        "INSERT INTO worker_catalog
             (worker, source_key, category, data_category, worker_kind, fetch_mode,
              deployment_kind, health_mode, priority, enabled)
         VALUES
             ('blocked-worker', 'LICENSE_REJECTED', 'EXTERNAL_STATIC', 'STATIONS',
              'BATCH_INGEST', 'HTTP_CSV', 'scheduled_task', 'interval', 10, false),
             ('derived-worker', NULL, 'DERIVED', 'ANALYTICS', 'DERIVED', 'COMPUTE',
              'scheduled_task', 'interval', 20, false)",
    )
    .execute(&state.db)
    .await
    .expect("license gate workers");

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/blocked-worker",
        &jar,
        IP_PATCH_LICENSE,
        json!({"enabled": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "conflict");
    assert_eq!(
        body["error"]["message"],
        "worker source is not approved for enabling"
    );

    let stored: bool =
        sqlx::query_scalar("SELECT enabled FROM worker_catalog WHERE worker = 'blocked-worker'")
            .fetch_one(&state.db)
            .await
            .expect("blocked worker state");
    assert!(!stored, "a refused enable must not change the stored state");

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/blocked-worker",
        &jar,
        IP_PATCH_LICENSE,
        json!({"enabled": false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], false);

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workers/derived-worker",
        &jar,
        IP_PATCH_LICENSE,
        json!({"enabled": true}),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a derived worker has no source license to clear"
    );
    assert_eq!(body_json(response).await["enabled"], true);

    let stored: bool =
        sqlx::query_scalar("SELECT enabled FROM worker_catalog WHERE worker = 'derived-worker'")
            .fetch_one(&state.db)
            .await
            .expect("derived worker state");
    assert!(stored);
}
