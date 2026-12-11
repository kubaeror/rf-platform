//! Phase C14b canonical BTS JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts -- --ignored`
//!
//! `GET /api/v1/bts` is authenticated, requires a bbox, gates on `BTS_MATCH`,
//! and derives the effective match state from visible UKE/OpenCelliD members.
//! `GET /api/v1/bts/{site_key}` adds member provenance and resolves a legacy
//! `cell:{id}` alias to the matched canonical site. `raw` never leaves the
//! database. No test contacts `opencellid.org`.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::DateTime;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;

use common::bts::{
    self, AMBIGUOUS_BBOX, BBOX, MIXED_BBOX, OPENCELLID_ATTRIBUTION, OPENCELLID_LICENSE,
    ORANGE_BBOX, RAW_SENTINEL, TILE_X, TILE_Y, TILE_Z, UKE_ATTRIBUTION,
};
use common::mvt::{MvtValue, mvt_layers};
use common::{CookieJar, body_bytes, body_json, login_as_admin, request, send, state};
use uuid::Uuid;

const IP_AUTH: &str = "198.51.100.240";
const IP_BBOX: &str = "198.51.100.241";
const IP_LIST: &str = "198.51.100.242";
const IP_DETAIL: &str = "198.51.100.243";
const IP_GATE: &str = "198.51.100.244";
const IP_CAP: &str = "198.51.100.245";
const IP_REFRESH: &str = "198.51.100.246";
const IP_ALIAS: &str = "198.51.100.251";
const IP_ALIAS_TILE: &str = "198.51.100.252";

const LIST: &str = "/api/v1/bts";
const MAX_DETAIL_CELLS: usize = 1000;
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

fn list_uri(query: &str) -> String {
    if query.is_empty() {
        LIST.to_string()
    } else {
        format!("{LIST}?{query}")
    }
}

fn detail_uri(site_key: &str) -> String {
    format!("{LIST}/{site_key}")
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn item<'a>(body: &'a Value, site_key: &str) -> &'a Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["site_key"] == site_key)
        .unwrap_or_else(|| panic!("missing site {site_key}: {body}"))
}

fn item_keys(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["site_key"].as_str().expect("site_key").to_string())
        .collect()
}

fn sorted(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values
}

fn license_sources(site: &Value) -> Vec<String> {
    site["licenses"]
        .as_array()
        .expect("licenses")
        .iter()
        .map(|entry| {
            entry["source"]
                .as_str()
                .expect("license source")
                .to_string()
        })
        .collect()
}

fn license_for<'a>(site: &'a Value, source: &str) -> &'a Value {
    site["licenses"]
        .as_array()
        .expect("licenses")
        .iter()
        .find(|entry| entry["source"] == source)
        .unwrap_or_else(|| panic!("missing {source} licence: {site}"))
}

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-6)
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    assert!(
        !serialized.contains(RAW_SENTINEL),
        "raw data must never reach a BTS response: {serialized}"
    );
    assert!(
        !serialized.contains("\"raw\""),
        "raw is not a BTS API field: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_requires_auth_and_bbox(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    for uri in [
        list_uri(&format!("bbox={BBOX}")),
        detail_uri("uke:not-a-real-key"),
    ] {
        let response = get(&app, &uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }

    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BBOX,
        "bts-bbox-admin",
        "bts bbox password",
    )
    .await;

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
    ] {
        let response = get(&app, &uri, &jar, IP_BBOX).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_groups_uke_bands_into_one_item(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-group-admin",
        "bts group password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let body = get_json(
        &app,
        &list_uri(&format!("bbox={ORANGE_BBOX}")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_no_raw(&body);
    assert_eq!(body["total"], 1);
    assert_eq!(body["source_enabled"], true);
    assert!(body["refreshed_at"].as_str().is_some());

    let orange = item(&body, &fixtures.orange_key);
    assert_eq!(orange["operator_key"], "orange");
    assert_eq!(orange["operator_name"], "Orange");
    assert_eq!(orange["match_state"], "MATCHED");
    assert_eq!(orange["confidence"], 99);
    assert_eq!(orange["network_types"], serde_json::json!(["LTE", "NR"]));
    assert_eq!(orange["has_uke"], true);
    assert_eq!(orange["has_opencellid"], true);
    assert_eq!(orange["cell_count"], 1);
    assert_eq!(orange["permit_count"], 2);
    assert_eq!(orange["status"], "ACTIVE");
    assert_eq!(orange["location_precision"], "UKE_PERMIT");
    assert_eq!(orange["location_name"], "Warszawa");
    assert!(approx(&orange["location"]["lat"], bts::ORANGE_LAT));
    assert!(approx(&orange["location"]["lon"], bts::ORANGE_LON));
    assert!(orange["last_seen_at"].as_str().is_some());
    assert_eq!(license_sources(orange), vec!["UKE", "OPENCELLID"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_source_filter_returns_uke_opencellid_and_matched(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-filter-admin",
        "bts filter password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    for (filter, expected) in [
        (
            "source=all",
            vec![
                fixtures.orange_key.clone(),
                fixtures.plus_key.clone(),
                fixtures.cell_only_key.clone(),
            ],
        ),
        (
            "source=uke",
            vec![fixtures.orange_key.clone(), fixtures.plus_key.clone()],
        ),
        (
            "source=opencellid",
            vec![fixtures.orange_key.clone(), fixtures.cell_only_key.clone()],
        ),
        ("source=matched", vec![fixtures.orange_key.clone()]),
        ("source=ambiguous", Vec::new()),
        ("operator=orange", vec![fixtures.orange_key.clone()]),
        ("network_type=NR", vec![fixtures.orange_key.clone()]),
        (
            "network_type=LTE",
            vec![fixtures.orange_key.clone(), fixtures.cell_only_key.clone()],
        ),
        (
            "status=ACTIVE",
            vec![fixtures.orange_key.clone(), fixtures.plus_key.clone()],
        ),
        ("status=OBSERVED", vec![fixtures.cell_only_key.clone()]),
    ] {
        let body = get_json(
            &app,
            &list_uri(&format!("bbox={BBOX}&{filter}")),
            &jar,
            IP_LIST,
        )
        .await;
        assert_eq!(
            sorted(item_keys(&body)),
            sorted(expected),
            "filter {filter}: {body}"
        );
    }

    let all = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_LIST).await;
    assert_eq!(all["total"], 3);
    let keys = item_keys(&all);
    assert_eq!(keys, sorted(keys.clone()), "list order is site_key ASC");

    let cell_only = item(&all, &fixtures.cell_only_key);
    assert_eq!(cell_only["operator_key"], "plus");
    assert_eq!(cell_only["operator_name"], Value::Null);
    assert_eq!(cell_only["match_state"], "OPENCELLID_ONLY");
    assert_eq!(cell_only["status"], "OBSERVED");
    assert_eq!(cell_only["has_uke"], false);
    assert_eq!(cell_only["has_opencellid"], true);
    assert_eq!(cell_only["cell_count"], 1);
    assert_eq!(cell_only["permit_count"], 0);
    assert_eq!(
        cell_only["network_types"],
        serde_json::json!(["LTE"]),
        "a cell-only site aggregates the visible cell radio"
    );
    assert_eq!(license_sources(cell_only), vec!["OPENCELLID"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_search_matches_operator_site_ref_and_cell_id(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-search-admin",
        "bts search password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    for (query, expected) in [
        ("Orange", vec![fixtures.orange_key.clone()]),
        ("WAW-01", vec![fixtures.orange_key.clone()]),
        ("KRK-01", vec![fixtures.plus_key.clone()]),
        ("PERMIT-ORANGE", vec![fixtures.orange_key.clone()]),
        ("BTS-LTE-ORANGE-3", vec![fixtures.orange_key.clone()]),
        ("4103", vec![fixtures.orange_key.clone()]),
        ("%25", Vec::new()),
    ] {
        let body = get_json(
            &app,
            &list_uri(&format!("bbox={BBOX}&q={query}")),
            &jar,
            IP_LIST,
        )
        .await;
        assert_eq!(
            sorted(item_keys(&body)),
            sorted(expected),
            "q={query}: {body}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_does_not_include_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-raw-admin",
        "bts raw password",
    )
    .await;
    bts::seed(&state.db).await;

    let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_LIST).await;
    assert_no_raw(&body);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_pagination_is_deterministic(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-page-admin",
        "bts page password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let first = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=2")),
        &jar,
        IP_LIST,
    )
    .await;
    let second = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=2&offset=2")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(first["limit"], 2);
    assert_eq!(second["limit"], 2);
    assert_eq!(first["total"], 3);
    assert_eq!(second["total"], 3);

    let first_keys = item_keys(&first);
    let second_keys = item_keys(&second);
    let mut combined = first_keys;
    combined.extend(second_keys);
    let full = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_LIST).await;
    assert_eq!(
        combined,
        item_keys(&full),
        "pages must continue the full site_key order without gaps"
    );
    assert_eq!(
        sorted(item_keys(&full)),
        sorted(vec![
            fixtures.orange_key.clone(),
            fixtures.plus_key.clone(),
            fixtures.cell_only_key.clone(),
        ])
    );

    let capped = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}&limit=99999")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(capped["limit"], 200);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_returns_uke_and_cell_provenance(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-detail-admin",
        "bts detail password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let body = get_json(&app, &detail_uri(&fixtures.orange_key), &jar, IP_DETAIL).await;
    assert_no_raw(&body);

    let site = &body["site"];
    assert_eq!(site["site_key"], fixtures.orange_key);
    assert_eq!(site["match_state"], "MATCHED");
    assert_eq!(site["cell_count"], 1);
    assert_eq!(site["permit_count"], 2);
    assert_eq!(body["cell_count"], 1);
    assert_eq!(body["cells_truncated"], false);
    assert_eq!(body["uke"].as_array().expect("uke").len(), 2);
    assert_eq!(body["opencellid"].as_array().expect("cells").len(), 1);

    let lte = body["uke"]
        .as_array()
        .expect("uke")
        .iter()
        .find(|member| member["network_type"] == "LTE")
        .expect("LTE UKE member");
    assert!(lte["network_site_id"].as_str().is_some());
    assert_eq!(lte["permit_number"], "PERMIT-ORANGE-LTE");
    assert_eq!(lte["site_ref"], "WAW-01");
    assert_eq!(lte["operator_name"], "Orange");
    assert_eq!(lte["band_min_hz"], 1_710_000_000_i64);
    assert_eq!(lte["band_max_hz"], 1_880_000_000_i64);
    assert_eq!(lte["center_hz"], 1_795_000_000_i64);
    assert_eq!(lte["status"], "ACTIVE");
    assert_eq!(lte["valid_from"], "2025-01-01");
    assert_eq!(lte["valid_to"], "2027-12-31");
    assert_eq!(lte["location_name"], "Warszawa");
    assert_eq!(lte["teryt_code"], "146501");
    assert_eq!(lte["source_type"], "GSM");
    assert_eq!(lte["source_dataset"], "LTE1800.xlsx");
    assert!(lte["source_url"].as_str().is_some());
    assert_eq!(lte["source_license"], "CC BY 4.0");
    assert!(lte["retrieved_at"].as_str().is_some());
    assert!(approx(&lte["location"]["lat"], bts::ORANGE_LAT));
    assert!(approx(&lte["location"]["lon"], bts::ORANGE_LON));

    let nr = body["uke"]
        .as_array()
        .expect("uke")
        .iter()
        .find(|member| member["network_type"] == "NR")
        .expect("NR UKE member");
    assert_eq!(nr["permit_number"], "PERMIT-ORANGE-NR");
    assert_eq!(nr["band_min_hz"], 1_920_000_000_i64);

    let cell = &body["opencellid"][0];
    assert_eq!(cell["cell_site_id"], fixtures.matched_cell_id);
    assert_eq!(cell["external_id"], "BTS-LTE-ORANGE-3");
    assert_eq!(cell["radio"], "LTE");
    assert_eq!(cell["mcc"], 260);
    assert_eq!(cell["mnc"], 3);
    assert_eq!(cell["lac"], 100);
    assert_eq!(cell["cid"], 4103);
    assert_eq!(cell["pci_psc"], 103);
    assert_eq!(cell["range_m"], 500);
    assert_eq!(cell["samples"], 50);
    assert_eq!(cell["precision"], "estimated");
    assert_eq!(cell["license"], OPENCELLID_LICENSE);
    assert_eq!(cell["attribution"], OPENCELLID_ATTRIBUTION);
    assert!(cell["first_seen_at"].as_str().is_some());
    assert!(cell["updated_at"].as_str().is_some());
    assert!(cell["fetched_at"].as_str().is_some());
    let (matched_lon, matched_lat) = bts::offset_point(bts::ORANGE_LON, bts::ORANGE_LAT, 40.0, 0.0);
    assert!(approx(&cell["location"]["lat"], matched_lat));
    assert!(approx(&cell["location"]["lon"], matched_lon));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_licences_are_per_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-licence-admin",
        "bts licence password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let matched = get_json(&app, &detail_uri(&fixtures.orange_key), &jar, IP_DETAIL).await;
    assert_eq!(license_sources(&matched["site"]), vec!["UKE", "OPENCELLID"]);
    let uke = license_for(&matched["site"], "UKE");
    assert_eq!(uke["license"], "CC BY 4.0");
    assert_eq!(uke["attribution"], UKE_ATTRIBUTION);
    let opencellid = license_for(&matched["site"], "OPENCELLID");
    assert_eq!(opencellid["license"], OPENCELLID_LICENSE);
    assert_eq!(opencellid["attribution"], OPENCELLID_ATTRIBUTION);

    let uke_only = get_json(&app, &detail_uri(&fixtures.plus_key), &jar, IP_DETAIL).await;
    assert_eq!(license_sources(&uke_only["site"]), vec!["UKE"]);
    assert_eq!(uke_only["site"]["match_state"], "UKE_ONLY");
    assert_eq!(uke_only["opencellid"].as_array().expect("cells").len(), 0);

    let cell_only = get_json(&app, &detail_uri(&fixtures.cell_only_key), &jar, IP_DETAIL).await;
    assert_eq!(license_sources(&cell_only["site"]), vec!["OPENCELLID"]);
    assert_eq!(cell_only["site"]["match_state"], "OPENCELLID_ONLY");
    assert_eq!(
        cell_only["site"]["network_types"],
        serde_json::json!(["LTE"]),
        "the detail summary aggregates the visible cell radio"
    );
    assert_eq!(cell_only["uke"].as_array().expect("uke").len(), 0);
    assert_eq!(cell_only["opencellid"][0]["radio"], "LTE");
    let only = license_for(&cell_only["site"], "OPENCELLID");
    assert_eq!(only["license"], OPENCELLID_LICENSE);
    assert_eq!(only["attribution"], OPENCELLID_ATTRIBUTION);

    let no_location = get_json(
        &app,
        &detail_uri(&fixtures.no_location_key),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert!(no_location["site"]["location"].is_null());
    assert_eq!(no_location["cell_count"], 1);
    let cell = &no_location["opencellid"][0];
    assert!(cell["location"].is_null());
    assert_eq!(cell["precision"], "estimated");
    assert_eq!(cell["attribution"], OPENCELLID_ATTRIBUTION);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_caps_cells_and_reports_total(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "bts-cap-admin",
        "bts cap password",
    )
    .await;
    bts::seed(&state.db).await;
    let anchor = bts::seed_cap_cells(&state.db, 1005).await;
    bts::run_matcher(&state.db).await;

    let cap_key = worker_runtime::sources::bts_matcher::cell_site_key(anchor);
    let body = get_json(&app, &detail_uri(&cap_key), &jar, IP_CAP).await;
    assert_eq!(
        body["opencellid"].as_array().expect("cells").len(),
        MAX_DETAIL_CELLS
    );
    assert_eq!(body["cell_count"], 1005);
    assert_eq!(body["cells_truncated"], true);
    assert_eq!(body["site"]["cell_count"], 1005);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_is_404_when_bts_match_source_disabled(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-detail-gate-admin",
        "bts detail gate password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        bts::set_bts_gate(&state.db, enabled, status).await;
        let response = get(&app, &detail_uri(&fixtures.orange_key), &jar, IP_GATE).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "enabled={enabled} status={status}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_is_empty_when_bts_match_source_disabled(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-list-gate-admin",
        "bts list gate password",
    )
    .await;
    bts::seed(&state.db).await;

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        bts::set_bts_gate(&state.db, enabled, status).await;
        let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
        assert_eq!(body["items"], serde_json::json!([]));
        assert_eq!(body["total"], 0);
        assert_eq!(body["source_enabled"], false);
        assert!(body["refreshed_at"].is_null());
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_reports_refreshed_at_and_source_enabled(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_REFRESH,
        "bts-refresh-admin",
        "bts refresh password",
    )
    .await;
    bts::seed_raw(&state.db).await;

    let before = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_REFRESH).await;
    assert_eq!(before["source_enabled"], true);
    assert!(before["refreshed_at"].is_null());
    assert_eq!(before["total"], 0);
    assert_eq!(before["items"], serde_json::json!([]));

    bts::run_matcher(&state.db).await;
    let after = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_REFRESH).await;
    assert_eq!(after["source_enabled"], true);
    let refreshed_at = after["refreshed_at"]
        .as_str()
        .expect("refreshed_at after a matcher run");
    DateTime::parse_from_rfc3339(refreshed_at).expect("RFC 3339 refreshed_at");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_excludes_opencellid_when_source_gated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-cell-gate-admin",
        "bts cell gate password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let before = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
    assert_eq!(
        sorted(item_keys(&before)),
        sorted(vec![
            fixtures.orange_key.clone(),
            fixtures.plus_key.clone(),
            fixtures.cell_only_key.clone(),
        ])
    );
    assert_eq!(
        item(&before, &fixtures.orange_key)["confidence"],
        99,
        "a visible match keeps the stored matched confidence"
    );

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        bts::set_opencellid_gate(&state.db, enabled, status).await;

        let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
        assert_eq!(
            sorted(item_keys(&body)),
            sorted(vec![fixtures.orange_key.clone(), fixtures.plus_key.clone(),]),
            "enabled={enabled} status={status}"
        );
        let orange = item(&body, &fixtures.orange_key);
        assert_eq!(orange["match_state"], "UKE_ONLY");
        assert_eq!(
            orange["confidence"], 100,
            "a UKE-only effective state must not keep a stale matched confidence"
        );
        assert_eq!(orange["has_opencellid"], false);
        assert_eq!(orange["cell_count"], 0);
        assert_eq!(license_sources(orange), vec!["UKE"]);

        let opencellid = get_json(
            &app,
            &list_uri(&format!("bbox={BBOX}&source=opencellid")),
            &jar,
            IP_GATE,
        )
        .await;
        assert_eq!(opencellid["total"], 0);

        let alias = get(
            &app,
            &detail_uri(&format!("cell:{}", fixtures.matched_cell_id)),
            &jar,
            IP_GATE,
        )
        .await;
        assert_eq!(
            alias.status(),
            StatusCode::NOT_FOUND,
            "a gated cell alias must not leak its matched site"
        );
    }

    bts::set_opencellid_gate(&state.db, true, "approved").await;
    let restored = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_GATE).await;
    assert_eq!(
        sorted(item_keys(&restored)),
        sorted(vec![
            fixtures.orange_key.clone(),
            fixtures.plus_key.clone(),
            fixtures.cell_only_key.clone(),
        ])
    );
    let orange = item(&restored, &fixtures.orange_key);
    assert_eq!(orange["match_state"], "MATCHED");
    assert_eq!(
        orange["confidence"], 99,
        "restoring the gate restores the stored matched confidence"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_rejects_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BBOX,
        "bts-asof-admin",
        "bts as-of password",
    )
    .await;

    for uri in [
        list_uri(&format!("bbox={BBOX}&as_of=2026-01-01")),
        list_uri(&format!("bbox={BBOX}&source=wifi")),
        list_uri(&format!("bbox={BBOX}&operator=nokia")),
        list_uri(&format!("bbox={BBOX}&network_type=WIFI")),
        list_uri(&format!("bbox={BBOX}&status=DEAD")),
        detail_uri("uke:test?as_of=2026-01-01"),
    ] {
        let response = get(&app, &uri, &jar, IP_BBOX).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_resolves_legacy_cell_key_to_matched_site(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-alias-admin",
        "bts alias password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let body = get_json(
        &app,
        &detail_uri(&format!("cell:{}", fixtures.matched_cell_id)),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(body["site"]["site_key"], fixtures.orange_key);
    assert_eq!(body["site"]["match_state"], "MATCHED");
    assert_eq!(body["cell_count"], 1);
    assert_eq!(
        body["opencellid"][0]["cell_site_id"],
        fixtures.matched_cell_id
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_is_404_for_unknown_key(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-unknown-admin",
        "bts unknown password",
    )
    .await;
    bts::seed(&state.db).await;

    for key in ["uke:0000000000000000", "cell:999999", "not-a-site-key"] {
        let response = get(&app, &detail_uri(key), &jar, IP_DETAIL).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{key}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_and_detail_include_ambiguous_cluster(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-ambiguous-admin",
        "bts ambiguous password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let ambiguous = get_json(
        &app,
        &list_uri(&format!("bbox={AMBIGUOUS_BBOX}&source=ambiguous")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(ambiguous["total"], 1);
    let site = item(&ambiguous, &fixtures.ambiguous_key);
    assert_eq!(site["match_state"], "AMBIGUOUS");
    assert_eq!(site["status"], "OBSERVED");
    assert_eq!(site["has_uke"], false);
    assert_eq!(site["has_opencellid"], true);
    assert_eq!(site["cell_count"], 1);
    assert_eq!(site["permit_count"], 0);
    assert_eq!(
        site["network_types"],
        serde_json::json!(["LTE"]),
        "an ambiguous cell-only site aggregates the visible cell radio"
    );
    assert_eq!(site["operator_key"], "orange");
    assert_eq!(license_sources(site), vec!["OPENCELLID"]);

    let all = get_json(
        &app,
        &list_uri(&format!("bbox={AMBIGUOUS_BBOX}")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(
        all["total"], 3,
        "two UKE-only candidates plus the ambiguous cell site"
    );

    let detail = get_json(&app, &detail_uri(&fixtures.ambiguous_key), &jar, IP_LIST).await;
    assert_eq!(detail["site"]["match_state"], "AMBIGUOUS");
    assert_eq!(detail["site"]["status"], "OBSERVED");
    assert_eq!(detail["cell_count"], 1);
    assert_eq!(detail["cells_truncated"], false);
    assert_eq!(detail["uke"].as_array().expect("uke").len(), 0);
    assert_eq!(detail["opencellid"].as_array().expect("cells").len(), 1);
    assert_eq!(
        detail["opencellid"][0]["external_id"],
        "BTS-LTE-AMBIGUOUS-3"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_list_reports_refreshed_at_fallback_without_sites(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_REFRESH,
        "bts-refresh-fallback-admin",
        "bts refresh fallback password",
    )
    .await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = '2026-12-05T06:00:00Z'::timestamptz,
             last_attempt_at = '2026-12-05T06:00:00Z'::timestamptz,
             stale = false
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("BTS_MATCH freshness fallback");

    let sites: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_sites")
        .fetch_one(&state.db)
        .await
        .expect("bts_sites count");
    assert_eq!(sites, 0);

    let body = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_REFRESH).await;
    assert_eq!(body["source_enabled"], true);
    assert_eq!(body["total"], 0);
    assert_eq!(body["items"], serde_json::json!([]));
    let refreshed_at = body["refreshed_at"]
        .as_str()
        .expect("refreshed_at from source_freshness");
    assert_eq!(
        DateTime::parse_from_rfc3339(refreshed_at).expect("RFC 3339 refreshed_at"),
        DateTime::parse_from_rfc3339("2026-12-05T06:00:00Z").expect("expected instant")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_uses_uke_license_fallback(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-licence-fallback-admin",
        "bts licence fallback password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let body = get_json(&app, &detail_uri(&fixtures.fallback_key), &jar, IP_DETAIL).await;
    assert_eq!(license_sources(&body["site"]), vec!["UKE"]);
    let licence = license_for(&body["site"], "UKE");
    assert_eq!(licence["license"], "CC BY 4.0");
    assert_eq!(licence["attribution"], UKE_ATTRIBUTION);
    assert_eq!(body["uke"].as_array().expect("uke").len(), 1);
    assert!(
        body["uke"][0]["source_license"].is_null(),
        "the fixture row must have a null source_license"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_status_precedence_is_active_expired_dead_observed_unknown(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "bts-status-admin",
        "bts status password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let mixed = get_json(
        &app,
        &list_uri(&format!("bbox={MIXED_BBOX}")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(item(&mixed, &fixtures.active_wins_key)["status"], "ACTIVE");
    assert_eq!(
        item(&mixed, &fixtures.expired_wins_key)["status"],
        "EXPIRED"
    );
    assert_eq!(item(&mixed, &fixtures.dead_key)["status"], "CONFIRMED_DEAD");

    let main = get_json(&app, &list_uri(&format!("bbox={BBOX}")), &jar, IP_LIST).await;
    assert_eq!(item(&main, &fixtures.cell_only_key)["status"], "OBSERVED");

    // `station_status` has no UNKNOWN value, so the final defensive branch is
    // unreachable through a normal fixture. Widen the test-only column and set
    // one derived member's raw status to UNKNOWN to exercise it.
    let dead_network_site_id: Uuid = sqlx::query_scalar(
        "SELECT network_site_id FROM bts_site_members
         WHERE site_key = $1 AND source_key = 'UKE'",
    )
    .bind(&fixtures.dead_key)
    .fetch_one(&state.db)
    .await
    .expect("dead site network id");
    for statement in [
        "ALTER TABLE network_sites DISABLE TRIGGER network_sites_record_state",
        "ALTER TABLE network_sites ALTER COLUMN status DROP DEFAULT",
        "ALTER TABLE network_sites ALTER COLUMN status TYPE text USING status::text",
    ] {
        sqlx::query(statement)
            .execute(&state.db)
            .await
            .unwrap_or_else(|error| panic!("{statement}: {error}"));
    }
    sqlx::query("UPDATE network_sites SET status = 'UNKNOWN' WHERE id = $1")
        .bind(dead_network_site_id)
        .execute(&state.db)
        .await
        .expect("unknown status fixture");

    let unknown = get_json(
        &app,
        &list_uri(&format!("bbox={MIXED_BBOX}")),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(item(&unknown, &fixtures.dead_key)["status"], "UNKNOWN");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_pins_exact_opencellid_attribution_literal(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "bts-literal-admin",
        "bts literal password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let body = get_json(&app, &detail_uri(&fixtures.cell_only_key), &jar, IP_DETAIL).await;
    let literal = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";
    assert_eq!(body["site"]["licenses"][0]["license"], "CC BY-SA 4.0");
    assert_eq!(body["site"]["licenses"][0]["attribution"], literal);
    assert_eq!(body["opencellid"][0]["license"], "CC BY-SA 4.0");
    assert_eq!(body["opencellid"][0]["attribution"], literal);
}

async fn insert_alias(pool: &PgPool, alias_key: &str, site_key: &str) {
    sqlx::query(
        "INSERT INTO bts_site_aliases (alias_key, site_key, reason)
         VALUES ($1, $2, 'cluster_membership_changed')",
    )
    .bind(alias_key)
    .bind(site_key)
    .execute(pool)
    .await
    .expect("insert a stable cluster alias");
}

fn tile_feature_site_keys(bytes: &[u8]) -> Vec<String> {
    let layers = mvt_layers(bytes);
    let sites = layers
        .iter()
        .find(|layer| layer.name == "bts_sites")
        .expect("bts_sites tile layer");
    sites
        .features
        .iter()
        .filter_map(|tags| {
            sites
                .properties(tags)
                .into_iter()
                .find(|(key, _)| *key == "site_key")
                .and_then(|(_, value)| match value {
                    MvtValue::String(value) => Some(value.clone()),
                    _ => None,
                })
        })
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_detail_resolves_stable_alias_and_404s_for_orphans(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ALIAS,
        "bts-stable-alias-admin",
        "bts stable alias password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    insert_alias(&state.db, "cell:700001", &fixtures.cell_only_key).await;
    let body = get_json(&app, &detail_uri("cell:700001"), &jar, IP_ALIAS).await;
    assert_eq!(
        body["site"]["site_key"], fixtures.cell_only_key,
        "an alias returns the current target site with its normal detail shape"
    );
    assert_eq!(body["site"]["match_state"], "OPENCELLID_ONLY");
    assert_eq!(body["cell_count"], 1);
    assert_no_raw(&body);

    // An exact site key always wins over an alias row with the same key.
    insert_alias(&state.db, &fixtures.cell_only_key, &fixtures.orange_key).await;
    let exact = get_json(&app, &detail_uri(&fixtures.cell_only_key), &jar, IP_ALIAS).await;
    assert_eq!(exact["site"]["site_key"], fixtures.cell_only_key);

    // An orphan alias must 404 and must not fall through to the legacy
    // `cell:{id}` member lookup, even when that cell currently belongs to a
    // visible site.
    insert_alias(
        &state.db,
        &format!("cell:{}", fixtures.matched_cell_id),
        "cell:99999999",
    )
    .await;
    let orphan = get(
        &app,
        &detail_uri(&format!("cell:{}", fixtures.matched_cell_id)),
        &jar,
        IP_ALIAS,
    )
    .await;
    assert_eq!(
        orphan.status(),
        StatusCode::NOT_FOUND,
        "an alias whose target no longer exists is an orphan, not a legacy cell alias"
    );

    for key in ["cell:799999", "uke:0000000000000000", "not-a-site-key"] {
        let response = get(&app, &detail_uri(key), &jar, IP_ALIAS).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{key}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_aliases_are_not_list_items_or_tile_features(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ALIAS_TILE,
        "bts-alias-tile-admin",
        "bts alias tile password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;
    insert_alias(&state.db, "cell:700002", &fixtures.cell_only_key).await;

    let list = get_json(
        &app,
        &list_uri(&format!("bbox={BBOX}")),
        &jar,
        IP_ALIAS_TILE,
    )
    .await;
    assert!(
        !item_keys(&list).contains(&"cell:700002".to_string()),
        "aliases never become list items: {list}"
    );

    let tile_uri = format!("/api/v1/map/tiles/bts_sites/{TILE_Z}/{TILE_X}/{TILE_Y}.mvt");
    let response = get(&app, &tile_uri, &jar, IP_ALIAS_TILE).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE)
    );
    let keys = tile_feature_site_keys(&body_bytes(response).await);
    assert!(
        !keys.contains(&"cell:700002".to_string()),
        "aliases never become tile features: {keys:?}"
    );
    assert!(
        keys.contains(&fixtures.cell_only_key),
        "the real target still renders: {keys:?}"
    );
}
