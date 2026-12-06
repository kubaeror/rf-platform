//! Phase C14a OpenCelliD JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test cell_sites -- --ignored`
//!
//! `GET /api/v1/cell-sites` is authenticated, requires a bbox, caps the page
//! at 5000, and is gated on OPENCELLID being enabled and licence-approved.
//! `GET /api/v1/cell-sites/{id}` is current-only and 404s for unknown,
//! inactive, or gated rows. Responses carry the exact CC BY-SA 4.0 licence,
//! attribution, and the `estimated` position caveat. `raw` never leaves the
//! database. No test contacts `opencellid.org`.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;

use common::cell_sites::{
    self, ATTRIBUTION, BBOX, GSM_ID, INACTIVE_ID, LICENSE, LTE_EXTERNAL_ID, LTE_ID,
    NULL_LOCATION_ID, OUTSIDE_ID, RAW_SENTINEL, UMTS_ID,
};
use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.220";
const IP_BBOX: &str = "198.51.100.221";
const IP_LIST: &str = "198.51.100.222";
const IP_DETAIL: &str = "198.51.100.223";
const IP_GATE: &str = "198.51.100.224";
const IP_CAP: &str = "198.51.100.225";
const IP_WRITES: &str = "198.51.100.226";

const LIST: &str = "/api/v1/cell-sites";

fn list_uri(query: &str) -> String {
    if query.is_empty() {
        LIST.to_string()
    } else {
        format!("{LIST}?{query}")
    }
}

fn detail_uri(id: i64) -> String {
    format!("{LIST}/{id}")
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn item(body: &Value, id: i64) -> &Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("missing cell site {id}: {body}"))
}

fn item_ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("cell site id"))
        .collect()
}

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-9)
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    assert!(
        !serialized.contains(RAW_SENTINEL),
        "raw data must never reach an API response: {serialized}"
    );
    assert!(
        !serialized.contains("\"raw\""),
        "raw is not an API field: {serialized}"
    );
}

fn assert_provenance(item: &Value) {
    assert_eq!(item["source"], "OPENCELLID");
    assert_eq!(item["license"], LICENSE);
    assert_eq!(item["attribution"], ATTRIBUTION);
    assert_eq!(item["precision"], "estimated");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [list_uri(&format!("bbox={BBOX}")), detail_uri(LTE_ID)] {
        let response = get(&app, &uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_list_requires_a_valid_bbox_and_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BBOX,
        "cell-bbox-admin",
        "cell bbox password",
    )
    .await;
    cell_sites::seed(&state.db).await;

    for uri in [
        list_uri(""),
        list_uri("bbox="),
        list_uri("bbox=1,2,3"),
        list_uri("bbox=1,2,3,4,5"),
        list_uri("bbox=a,b,c,d"),
        list_uri("bbox=1,2,NaN,4"),
        list_uri("bbox=2,1,1,2"),
        list_uri("bbox=-181,1,1,2"),
        list_uri("bbox=13,-90,25,90"),
        list_uri(&format!("bbox={BBOX}&radio=WIFI")),
        list_uri(&format!("bbox={BBOX}&mcc=1000")),
        list_uri(&format!("bbox={BBOX}&mnc=1000")),
        list_uri(&format!("bbox={BBOX}&as_of=2026-01-01")),
    ] {
        let response = get(&app, &uri, &jar, IP_BBOX).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    let response = get(
        &app,
        &format!("{}/{LTE_ID}?as_of=2026-01-01", LIST),
        &jar,
        IP_BBOX,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_list_returns_factual_fields_and_attribution(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "cell-list-admin",
        "cell list password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;

    let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_LIST).await;
    assert_no_raw(&body);
    assert_eq!(body["total"], fixtures.mapped_rows);
    assert_eq!(body["limit"], 5000);
    assert_eq!(body["offset"], 0);
    assert_eq!(item_ids(&body), vec![LTE_ID, GSM_ID, UMTS_ID]);

    let lte = item(&body, LTE_ID);
    assert_provenance(lte);
    assert_eq!(lte["external_id"], LTE_EXTERNAL_ID);
    assert_eq!(lte["radio"], "LTE");
    assert_eq!(lte["mcc"], 260);
    assert_eq!(lte["mnc"], 1);
    assert_eq!(lte["lac"], 12345);
    assert_eq!(lte["cid"], 6789);
    assert_eq!(lte["pci_psc"], 123);
    assert_eq!(lte["range_m"], 1500);
    assert_eq!(lte["samples"], 12);
    assert!(lte["first_seen_at"].as_str().is_some());
    assert!(lte["updated_at"].as_str().is_some());
    assert!(lte["fetched_at"].as_str().is_some());
    assert!(approx(&lte["lat"], 52.2), "lat: {lte}");
    assert!(approx(&lte["lon"], 21.0), "lon: {lte}");
    assert_eq!(lte["geometry"]["type"], "Point");
    let coordinates = lte["geometry"]["coordinates"]
        .as_array()
        .expect("coordinates");
    assert!(approx(&coordinates[0], 21.0));
    assert!(approx(&coordinates[1], 52.2));
    let bbox = lte["bbox"].as_array().expect("bbox");
    assert_eq!(bbox.len(), 4);
    for (value, expected) in bbox.iter().zip([21.0, 52.2, 21.0, 52.2]) {
        assert!(approx(value, expected), "bbox: {lte}");
    }

    // Range/samples are optional upstream values and stay null, never invented.
    let umts = item(&body, UMTS_ID);
    assert_eq!(umts["radio"], "UMTS");
    assert_eq!(umts["pci_psc"], 321);
    assert!(umts["range_m"].is_null());
    assert!(umts["samples"].is_null());

    let ids = item_ids(&body);
    assert!(
        !ids.contains(&NULL_LOCATION_ID),
        "bbox excludes null geometry"
    );
    assert!(!ids.contains(&INACTIVE_ID), "inactive rows never list");
    assert!(!ids.contains(&OUTSIDE_ID), "outside-bbox rows never list");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_list_filters_by_radio_mnc_mcc_and_pages(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "cell-filter-admin",
        "cell filter password",
    )
    .await;
    cell_sites::seed(&state.db).await;

    for (query, expected) in [
        (format!("bbox={BBOX}&radio=lte"), vec![LTE_ID]),
        (format!("bbox={BBOX}&radio=GSM"), vec![GSM_ID]),
        (format!("bbox={BBOX}&mnc=2"), vec![GSM_ID]),
        (
            format!("bbox={BBOX}&mcc=260"),
            vec![LTE_ID, GSM_ID, UMTS_ID],
        ),
        (format!("bbox={BBOX}&radio=UMTS&mnc=1"), vec![UMTS_ID]),
        (format!("bbox={BBOX}&radio=LTE&mnc=2"), Vec::<i64>::new()),
        (format!("bbox={BBOX}&mcc=262"), Vec::<i64>::new()),
        ("bbox=21.04,52.17,21.06,52.19".to_string(), vec![UMTS_ID]),
    ] {
        let body = get_json(&app, &list_uri(&query), &jar, IP_LIST).await;
        assert_eq!(item_ids(&body), expected, "{query}");
        assert_eq!(body["total"], expected.len() as i64, "{query}");
    }

    let first = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=2")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(first["limit"], 2);
    assert_eq!(first["total"], 3);
    assert_eq!(item_ids(&first), vec![LTE_ID, GSM_ID]);

    let second = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=2&offset=2")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(second["offset"], 2);
    assert_eq!(item_ids(&second), vec![UMTS_ID]);

    let capped = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=99999")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(capped["limit"], 5000);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_detail_returns_estimated_fields_and_404s_inactive_rows(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "cell-detail-admin",
        "cell detail password",
    )
    .await;
    cell_sites::seed(&state.db).await;

    let body = get_json(&app, &detail_uri(LTE_ID), &jar, IP_DETAIL).await;
    assert_no_raw(&body);
    assert_eq!(body["id"], LTE_ID);
    assert_provenance(&body);
    assert_eq!(body["external_id"], LTE_EXTERNAL_ID);
    assert_eq!(body["radio"], "LTE");
    assert_eq!(body["mcc"], 260);
    assert_eq!(body["mnc"], 1);
    assert_eq!(body["lac"], 12345);
    assert_eq!(body["cid"], 6789);
    assert_eq!(body["pci_psc"], 123);
    assert_eq!(body["range_m"], 1500);
    assert_eq!(body["samples"], 12);

    // A row with no published usable coordinate is still a valid detail row.
    let no_location = get_json(&app, &detail_uri(NULL_LOCATION_ID), &jar, IP_DETAIL).await;
    assert_no_raw(&no_location);
    assert!(no_location["geometry"].is_null());
    assert!(no_location["bbox"].is_null());
    assert!(no_location["lat"].is_null());
    assert!(no_location["lon"].is_null());
    assert_eq!(no_location["precision"], "estimated");

    for id in [INACTIVE_ID, 999_999] {
        let response = get(&app, &detail_uri(id), &jar, IP_DETAIL).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{id}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_are_source_gated_for_list_and_detail(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "cell-gate-admin",
        "cell gate password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;

    let gate: (bool, String) = sqlx::query_as(
        "SELECT enabled, license_status FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_one(&state.db)
    .await
    .expect("source gate");
    assert_eq!(gate, (true, "approved".to_string()));

    let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
    assert_eq!(body["total"], fixtures.mapped_rows);

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        cell_sites::set_source_gate(&state.db, enabled, status).await;

        let gated = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
        assert_eq!(gated["total"], 0, "enabled={enabled} status={status}");
        assert!(gated["items"].as_array().expect("items").is_empty());

        let response = get(&app, &detail_uri(LTE_ID), &jar, IP_GATE).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "enabled={enabled} status={status}"
        );
    }

    cell_sites::set_source_gate(&state.db, true, "approved").await;
    let restored = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
    assert_eq!(restored["total"], fixtures.mapped_rows);
    let restored_detail = get_json(&app, &detail_uri(LTE_ID), &jar, IP_GATE).await;
    assert_eq!(restored_detail["id"], LTE_ID);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_page_is_capped_at_5000(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "cell-cap-admin",
        "cell cap password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;
    cell_sites::seed_cap_rows(&state.db, 5005).await;

    let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_CAP).await;
    assert_eq!(body["limit"], 5000);
    assert_eq!(
        body["total"],
        fixtures.mapped_rows + 5005,
        "the count is not capped, only the page"
    );
    assert_eq!(body["items"].as_array().expect("items").len(), 5000);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_sites_reads_never_write_or_leak_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WRITES,
        "cell-write-admin",
        "cell write password",
    )
    .await;
    cell_sites::seed(&state.db).await;

    sqlx::query(
        "CREATE OR REPLACE FUNCTION reject_cell_api_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'cell API attempted to write %', TG_TABLE_NAME;
         END
         $$",
    )
    .execute(&state.db)
    .await
    .expect("reject function");

    for table in [
        "cell_sites",
        "stations",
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
        "external_sites",
        "external_maritime_features",
        "external_bathymetry_contours",
        "external_seabed_habitats",
        "infra_atlas_probe",
        "source_catalog",
        "source_freshness",
    ] {
        let sql = format!(
            "CREATE TRIGGER reject_cell_api_write
             BEFORE INSERT OR UPDATE OR DELETE ON {table}
             FOR EACH ROW EXECUTE FUNCTION reject_cell_api_write()"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&state.db)
            .await
            .unwrap_or_else(|error| panic!("trigger on {table}: {error}"));
    }

    for uri in [
        list_uri(&format!("bbox={BBOX}")),
        detail_uri(LTE_ID),
        format!(
            "/api/v1/map/tiles/cell_sites/{}/{}/{}.mvt",
            cell_sites::TILE_Z,
            cell_sites::TILE_X,
            cell_sites::TILE_Y
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_WRITES).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let text = body_text(response).await;
        assert!(!text.contains(RAW_SENTINEL), "raw sentinel leaked to {uri}");
    }

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM cell_sites")
        .fetch_one(&state.db)
        .await
        .expect("cell count");
    assert_eq!(rows, 6);
}
