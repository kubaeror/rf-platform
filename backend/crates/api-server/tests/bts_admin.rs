//! Admin BTS endpoint tests: operator-alias CRUD and the D01 ambiguous
//! review queue with match overrides.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_admin -- --ignored`
//!
//! The admin MNC alias map is a curated override over the matcher's built-in
//! Polish MNC map. These tests pin validation, CSRF/admin enforcement, the
//! upsert-on-duplicate contract, and hard delete. The match-override tests pin
//! the gated ambiguous listing, candidate compatibility, validation, one
//! active decision per cell, and the soft revoke.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::db::bts_admin::{
    CANDIDATE_RADIUS_M as API_CANDIDATE_RADIUS_M, operator_key_for_mnc as api_operator_key_for_mnc,
    technologies_compatible as api_technologies_compatible,
};
use api_server::{Role, app};
use worker_runtime::sources::bts_matcher::{
    CANDIDATE_RADIUS_M as MATCHER_CANDIDATE_RADIUS_M,
    operator_key_for_mnc as matcher_operator_key_for_mnc,
    technologies_compatible as matcher_technologies_compatible,
};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

#[test]
fn api_candidate_radius_technology_and_operator_policy_match_the_matcher() {
    assert_eq!(
        API_CANDIDATE_RADIUS_M, MATCHER_CANDIDATE_RADIUS_M,
        "the ambiguous listing must use the matcher's search window"
    );
    assert_eq!(
        API_CANDIDATE_RADIUS_M, 500.0,
        "the shared candidate window is pinned at 500 m"
    );

    let technologies = [
        "GSM", "UMTS", "LTE", "NR", "GSM-R", "CDMA", "IOT", "UNKNOWN", "",
    ];
    for uke in technologies {
        for cell in technologies {
            assert_eq!(
                api_technologies_compatible(uke, cell),
                matcher_technologies_compatible(uke, cell),
                "API and matcher disagree on technology compatibility ({uke:?}, {cell:?})"
            );
        }
    }

    // Pin the intent independently of the two implementations.
    assert!(api_technologies_compatible("LTE", "NR"));
    assert!(api_technologies_compatible("GSM", "UMTS"));
    assert!(!api_technologies_compatible("GSM-R", "LTE"));
    assert!(!api_technologies_compatible("CDMA", "LTE"));
    assert!(!api_technologies_compatible("IOT", "LTE"));
    assert!(!api_technologies_compatible("UNKNOWN", "LTE"));

    // The override validator resolves the cell operator with the matcher's
    // alias-first/built-in-map fallback, so both copies must agree for every
    // MNC the admin API accepts.
    for mnc in [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(3),
        Some(6),
        Some(9),
        Some(260),
    ] {
        assert_eq!(
            api_operator_key_for_mnc(mnc),
            matcher_operator_key_for_mnc(mnc),
            "API and matcher disagree on the built-in operator key for {mnc:?}"
        );
    }
    for mnc in 0..=999 {
        assert_eq!(
            api_operator_key_for_mnc(Some(mnc)),
            matcher_operator_key_for_mnc(Some(mnc)),
            "API and matcher disagree on the built-in operator key for MNC {mnc}"
        );
    }
    assert_eq!(api_operator_key_for_mnc(Some(6)), "play");
    assert_eq!(api_operator_key_for_mnc(Some(9)), "unknown");
    assert_eq!(api_operator_key_for_mnc(None), "unknown");
}

const IP_ALIAS_CRUD: &str = "198.51.100.60";
const IP_ALIAS_FORBIDDEN: &str = "198.51.100.61";

const LIST_URI: &str = "/api/v1/admin/bts/operator-aliases";

fn alias_uri(mcc: i16, mnc: i16) -> String {
    format!("{LIST_URI}/{mcc}/{mnc}")
}

fn alias_count(body: &Value) -> usize {
    body["aliases"].as_array().expect("aliases array").len()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operator_alias_admin_crud_upserts_validates_and_requires_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ALIAS_CRUD,
        "alias-admin",
        "alias admin password",
    )
    .await;

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(alias_count(&body_json(response).await), 0);

    // Mutations require the CSRF token even for an authenticated admin.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            false,
            Some(json!({"mcc": 260, "mnc": 9, "operator_key": "orange"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count");
    assert_eq!(rows, 0, "a CSRF failure must not write an alias");

    for payload in [
        json!({"mcc": 260, "mnc": 9, "operator_key": "unknown"}),
        json!({"mcc": 260, "mnc": 9, "operator_key": "nokia"}),
        json!({"mcc": 100, "mnc": 9, "operator_key": "orange"}),
        json!({"mcc": 260, "mnc": 1000, "operator_key": "orange"}),
        json!({"mcc": 260, "mnc": -1, "operator_key": "orange"}),
    ] {
        let response = send(
            &app,
            request(
                Method::POST,
                LIST_URI,
                IP_ALIAS_CRUD,
                &jar,
                true,
                Some(payload.clone()),
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "payload must be rejected: {payload}"
        );
    }

    // `mcc` is optional and defaults to 260; the operator key is normalized to
    // lower case and the optional name is trimmed.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({
                "mnc": 9,
                "operator_key": "Orange",
                "operator_name": "  Orange Polska  ",
                "is_active": true
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    assert_eq!(created["mcc"], 260);
    assert_eq!(created["mnc"], 9);
    assert_eq!(created["operator_key"], "orange");
    assert_eq!(created["operator_name"], "Orange Polska");
    assert_eq!(created["source_key"], "ADMIN");
    assert_eq!(created["is_active"], true);
    assert_eq!(created["created_by"], admin_id.to_string());

    // A duplicate `(mcc, mnc)` is an upsert, not a conflict.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({
                "mcc": 260,
                "mnc": 9,
                "operator_key": "play",
                "operator_name": null,
                "is_active": true
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let upserted = body_json(response).await;
    assert_eq!(upserted["operator_key"], "play");
    assert!(upserted["operator_name"].is_null());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count after upsert");
    assert_eq!(rows, 1, "an upsert must keep exactly one row");

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = body_json(response).await;
    assert_eq!(alias_count(&listed), 1);
    assert_eq!(listed["aliases"][0]["operator_key"], "play");

    // PATCH requires CSRF, rejects an empty body and an unknown operator, and
    // 404s for a missing key.
    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            false,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"operator_key": "unknown"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"operator_key": "plus", "is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let patched = body_json(response).await;
    assert_eq!(patched["operator_key"], "plus");
    assert_eq!(patched["is_active"], false);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 404),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // DELETE also requires CSRF and is a hard delete.
    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(alias_count(&body_json(response).await), 0);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operator_alias_admin_routes_are_admin_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(
        &state.db,
        "alias-user",
        "alias user password",
        Role::User,
        true,
    )
    .await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_ALIAS_FORBIDDEN,
        "alias-user",
        "alias user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_FORBIDDEN, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            Some(json!({"mcc": 260, "mnc": 9, "operator_key": "orange"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count");
    assert_eq!(rows, 0, "a non-admin must never write an alias");

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            LIST_URI,
            IP_ALIAS_FORBIDDEN,
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

const AMBIGUOUS_URI: &str = "/api/v1/admin/bts/ambiguous";
const OVERRIDES_URI: &str = "/api/v1/admin/bts/overrides";

const OPENCELLID_ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";

fn metres_to_lat(metres: f64) -> f64 {
    metres / 111_195.0
}

async fn insert_cell(
    pool: &PgPool,
    external_id: &str,
    radio: &str,
    mnc: Option<i16>,
    active: bool,
    lat: f64,
    lon: f64,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location, active,
              license, attribution, fetched_at)
         VALUES ('OPENCELLID', $1, $2, 260, $3, 100, 200,
                 ST_SetSRID(ST_MakePoint($6, $5), 4326)::geography, $4,
                 'CC BY-SA 4.0', $7, now())
         RETURNING id",
    )
    .bind(external_id)
    .bind(radio)
    .bind(mnc)
    .bind(active)
    .bind(lat)
    .bind(lon)
    .bind(OPENCELLID_ATTRIBUTION)
    .fetch_one(pool)
    .await
    .expect("cell site row")
}

/// Seeds one UKE permit plus its derived `bts_sites`/`bts_site_members` rows.
/// Deliberately 8 parameters: the helper mirrors the raw UKE permit shape
/// one-to-one so the seeded rows stay readable next to the API assertions.
#[allow(clippy::too_many_arguments)]
async fn insert_uke_site(
    pool: &PgPool,
    site_key: &str,
    operator_key: &str,
    network_type: &str,
    permit_number: &str,
    site_ref: &str,
    lat: f64,
    lon: f64,
) {
    let business_key = format!("{permit_number:0<64}");
    let row_hash = format!("{permit_number:0<64}");
    let network_site_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO network_sites
             (business_key, source_type, permit_number, network_type, site_ref,
              location, status, source_dataset, source_url, source_license,
              retrieved_at, row_hash)
         VALUES ($1, 'UKE_RRL', $2, $3, $4,
                 ST_SetSRID(ST_MakePoint($6, $5), 4326)::geography,
                 'ACTIVE'::station_status, 'RRL', 'https://example.test/rrl',
                 'CC BY 4.0', now(), $7)
         RETURNING id",
    )
    .bind(business_key)
    .bind(permit_number)
    .bind(network_type)
    .bind(site_ref)
    .bind(lat)
    .bind(lon)
    .bind(row_hash)
    .fetch_one(pool)
    .await
    .expect("network site row");

    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location, location_precision, match_state,
              confidence, match_method, refreshed_at)
         VALUES ($1, $2, ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography,
                 'UKE_PERMIT', 'UKE_ONLY', 100, 'uke_only', now())",
    )
    .bind(site_key)
    .bind(operator_key)
    .bind(lat)
    .bind(lon)
    .execute(pool)
    .await
    .expect("uke bts site");

    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, network_site_id, confidence, match_method)
         VALUES ($1, 'UKE', $2, 100, 'uke_only')",
    )
    .bind(site_key)
    .bind(network_site_id)
    .execute(pool)
    .await
    .expect("uke member");
}

async fn insert_ambiguous_cell(pool: &PgPool, cell_site_id: i64, operator_key: &str) {
    let site_key = format!("cell:{cell_site_id}");
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              match_method, refreshed_at)
         VALUES ($1, $2, 'ESTIMATED', 'AMBIGUOUS', 0, 'multiple_candidates', now())",
    )
    .bind(&site_key)
    .bind(operator_key)
    .execute(pool)
    .await
    .expect("ambiguous bts site");

    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         VALUES ($1, 'OPENCELLID', $2, 0, 'multiple_candidates')",
    )
    .bind(&site_key)
    .bind(cell_site_id)
    .execute(pool)
    .await
    .expect("ambiguous cell member");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ambiguous_listing_returns_only_visible_cells_with_compatible_candidates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.70",
        "amb-admin",
        "ambiguous admin password",
    )
    .await;

    // Two same-operator UKE candidates inside the matcher radius and one
    // different-operator site that must never appear as a candidate.
    insert_uke_site(
        &state.db,
        "uke:aaaaaaaaaaaaaaaa",
        "play",
        "LTE",
        "PERMIT-A",
        "SITE-A",
        52.2,
        21.0,
    )
    .await;
    insert_uke_site(
        &state.db,
        "uke:bbbbbbbbbbbbbbbb",
        "play",
        "LTE",
        "PERMIT-B",
        "SITE-B",
        52.2 + metres_to_lat(30.0),
        21.0,
    )
    .await;
    insert_uke_site(
        &state.db,
        "uke:cccccccccccccccc",
        "orange",
        "LTE",
        "PERMIT-C",
        "SITE-C",
        52.2 + metres_to_lat(10.0),
        21.0,
    )
    .await;
    // Same operator but outside the matcher's 500 m candidate radius.
    insert_uke_site(
        &state.db,
        "uke:1111111111111111",
        "play",
        "LTE",
        "PERMIT-D",
        "SITE-D",
        52.2 + metres_to_lat(600.0),
        21.0,
    )
    .await;
    // Same operator and inside the radius, but isolated GSM-R never matches LTE.
    insert_uke_site(
        &state.db,
        "uke:2222222222222222",
        "play",
        "GSM-R",
        "PERMIT-E",
        "SITE-E",
        52.2 + metres_to_lat(10.0),
        21.0,
    )
    .await;

    let cell_id = insert_cell(
        &state.db,
        "LTE:260:6:100:200",
        "LTE",
        Some(6),
        true,
        52.2 + metres_to_lat(10.0),
        21.0,
    )
    .await;
    insert_ambiguous_cell(&state.db, cell_id, "play").await;

    // An inactive cell with an ambiguous site row must stay invisible.
    let hidden_id = insert_cell(
        &state.db,
        "LTE:260:6:100:201",
        "LTE",
        Some(6),
        false,
        52.2 + metres_to_lat(10.0),
        21.0,
    )
    .await;
    insert_ambiguous_cell(&state.db, hidden_id, "play").await;

    // A cell attached to a UKE site is no longer ambiguous.
    let matched_id = insert_cell(
        &state.db,
        "LTE:260:6:100:202",
        "LTE",
        Some(6),
        true,
        52.2 + metres_to_lat(10.0),
        21.0,
    )
    .await;
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              match_method, refreshed_at)
         VALUES ('uke:dddddddddddddddd', 'play', 'UKE_PERMIT', 'MATCHED', 90,
                 'operator_tech_distance', now())",
    )
    .execute(&state.db)
    .await
    .expect("matched site");
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         VALUES ('uke:dddddddddddddddd', 'OPENCELLID', $1, 90, 'operator_tech_distance')",
    )
    .bind(matched_id)
    .execute(&state.db)
    .await
    .expect("matched member");

    let response = send(
        &app,
        request(
            Method::GET,
            AMBIGUOUS_URI,
            "198.51.100.70",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let cells = body["cells"].as_array().expect("cells array");
    assert_eq!(cells.len(), 1, "only the visible ambiguous cell is listed");

    let cell = &cells[0];
    assert_eq!(cell["cell_site_id"], cell_id);
    assert_eq!(cell["mcc"], 260);
    assert_eq!(cell["mnc"], 6);
    assert_eq!(cell["lac"], 100);
    assert_eq!(cell["cid"], 200);
    assert_eq!(cell["radio"], "LTE");
    assert_eq!(cell["location"]["lat"], 52.2 + metres_to_lat(10.0));
    assert!(cell["active_override"].is_null());
    assert!(
        cell.get("raw").is_none() && cell.get("external_id").is_none(),
        "no raw OpenCelliD fields are exposed"
    );

    let candidates = cell["candidates"].as_array().expect("candidates array");
    assert_eq!(candidates.len(), 2, "two compatible candidates");
    assert_eq!(candidates[0]["site_key"], "uke:aaaaaaaaaaaaaaaa");
    assert_eq!(candidates[0]["operator_key"], "play");
    assert_eq!(candidates[0]["distance_m"], 10);
    assert_eq!(candidates[0]["network_types"][0], "LTE");
    assert_eq!(candidates[0]["permit_number"], "PERMIT-A");
    assert_eq!(candidates[0]["site_ref"], "SITE-A");
    assert_eq!(candidates[1]["site_key"], "uke:bbbbbbbbbbbbbbbb");
    assert_eq!(candidates[1]["distance_m"], 20);
    for candidate in candidates {
        assert_ne!(
            candidate["site_key"], "uke:cccccccccccccccc",
            "a different-operator site is never a candidate"
        );
        assert_ne!(
            candidate["site_key"], "uke:1111111111111111",
            "a site outside the matcher radius is never a candidate"
        );
        assert_ne!(
            candidate["site_key"], "uke:2222222222222222",
            "a technology-incompatible site is never a candidate"
        );
    }

    // Gating the OpenCelliD source hides every ambiguous cell.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OPENCELLID'")
        .execute(&state.db)
        .await
        .expect("disable OPENCELLID");
    let response = send(
        &app,
        request(
            Method::GET,
            AMBIGUOUS_URI,
            "198.51.100.70",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_json(response).await["cells"]
            .as_array()
            .expect("cells")
            .is_empty(),
        "a gated OpenCelliD source must not leak ambiguous cells"
    );

    // Gating the derived BTS_MATCH source also empties the queue.
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'OPENCELLID'")
        .execute(&state.db)
        .await
        .expect("re-enable OPENCELLID");
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BTS_MATCH'")
        .execute(&state.db)
        .await
        .expect("disable BTS_MATCH");
    let response = send(
        &app,
        request(
            Method::GET,
            AMBIGUOUS_URI,
            "198.51.100.70",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_json(response).await["cells"]
            .as_array()
            .expect("cells")
            .is_empty(),
        "a gated BTS_MATCH source must not leak ambiguous cells"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn override_admin_crud_validates_requires_csrf_and_soft_revokes(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.71",
        "override-admin",
        "override admin password",
    )
    .await;

    insert_uke_site(
        &state.db,
        "uke:aaaaaaaaaaaaaaaa",
        "play",
        "LTE",
        "PERMIT-A",
        "SITE-A",
        52.2,
        21.0,
    )
    .await;
    let cell_id = insert_cell(
        &state.db,
        "LTE:260:6:100:300",
        "LTE",
        Some(6),
        true,
        52.2,
        21.0,
    )
    .await;
    insert_ambiguous_cell(&state.db, cell_id, "play").await;

    // Two current UKE targets the matcher would skip for this cell: a
    // different operator and an isolated technology.
    insert_uke_site(
        &state.db,
        "uke:dddddddddddddddd",
        "orange",
        "LTE",
        "PERMIT-D",
        "SITE-D",
        52.2,
        21.0,
    )
    .await;
    insert_uke_site(
        &state.db,
        "uke:eeeeeeeeeeeeeeee",
        "play",
        "GSM-R",
        "PERMIT-E",
        "SITE-E",
        52.2,
        21.0,
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_json(response).await["overrides"]
            .as_array()
            .expect("overrides")
            .is_empty(),
        "the override list starts empty"
    );

    // Mutations require the CSRF token even for an authenticated admin.
    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            false,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "LEAVE_CELL_ONLY",
                "reason": "one"
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    for payload in [
        json!({"cell_site_id": cell_id, "action": "BOGUS", "reason": "one"}),
        json!({"cell_site_id": cell_id, "action": "MATCH", "reason": "one"}),
        json!({
            "cell_site_id": cell_id,
            "action": "LEAVE_CELL_ONLY",
            "target_site_key": "uke:aaaaaaaaaaaaaaaa",
            "reason": "one",
        }),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "uke:aaaaaaaaaaaaaaaa",
            "reason": "   ",
        }),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "uke:aaaaaaaaaaaaaaaa",
            "reason": "x".repeat(501),
        }),
        json!({"cell_site_id": 999_999, "action": "LEAVE_CELL_ONLY", "reason": "one"}),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "cell:5",
            "reason": "one",
        }),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "uke:ffffffffffffffff",
            "reason": "one",
        }),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "uke:dddddddddddddddd",
            "reason": "one",
        }),
        json!({
            "cell_site_id": cell_id,
            "action": "MATCH",
            "target_site_key": "uke:eeeeeeeeeeeeeeee",
            "reason": "one",
        }),
    ] {
        let response = send(
            &app,
            request(
                Method::POST,
                OVERRIDES_URI,
                "198.51.100.71",
                &jar,
                true,
                Some(payload.clone()),
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "payload must be rejected: {payload}"
        );
    }

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_match_overrides")
        .fetch_one(&state.db)
        .await
        .expect("override count");
    assert_eq!(rows, 0, "a rejected MATCH target must not write a row");

    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            true,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "MATCH",
                "target_site_key": "uke:aaaaaaaaaaaaaaaa",
                "reason": "  korekta po przeglądzie  ",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    let override_id = created["id"].as_i64().expect("override id");
    assert_eq!(created["cell_site_id"], cell_id);
    assert_eq!(created["action"], "MATCH");
    assert_eq!(created["target_site_key"], "uke:aaaaaaaaaaaaaaaa");
    assert_eq!(created["reason"], "korekta po przeglądzie");
    assert_eq!(created["created_by"], admin_id.to_string());
    assert!(created["revoked_at"].is_null());
    assert!(created["revoked_by"].is_null());

    let response = send(
        &app,
        request(
            Method::GET,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = body_json(response).await;
    let overrides = listed["overrides"].as_array().expect("overrides array");
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0]["id"], override_id);
    assert_eq!(overrides[0]["action"], "MATCH");

    // The active override also shows up on the ambiguous queue row.
    let response = send(
        &app,
        request(
            Method::GET,
            AMBIGUOUS_URI,
            "198.51.100.71",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let queue = body_json(response).await;
    let cells = queue["cells"].as_array().expect("cells array");
    assert!(
        cells.iter().any(|cell| {
            cell["cell_site_id"] == cell_id && cell["active_override"]["id"] == override_id
        }),
        "an overridden cell stays in the queue with its active override"
    );

    // One active override per cell.
    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            true,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "LEAVE_CELL_ONLY",
                "reason": "one",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // DELETE requires CSRF and soft-revokes with the audit identity.
    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("{OVERRIDES_URI}/{override_id}"),
            "198.51.100.71",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("{OVERRIDES_URI}/{override_id}"),
            "198.51.100.71",
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let revoked: (Option<chrono::DateTime<chrono::Utc>>, Option<uuid::Uuid>) =
        sqlx::query_as("SELECT revoked_at, revoked_by FROM bts_match_overrides WHERE id = $1")
            .bind(override_id)
            .fetch_one(&state.db)
            .await
            .expect("revoked override row");
    assert!(revoked.0.is_some(), "a revoke is a soft delete");
    assert_eq!(revoked.1, Some(admin_id), "revoked_by records the admin");

    let response = send(
        &app,
        request(
            Method::GET,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert!(
        body_json(response).await["overrides"]
            .as_array()
            .expect("overrides")
            .is_empty(),
        "the list shows only active overrides"
    );

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("{OVERRIDES_URI}/{override_id}"),
            "198.51.100.71",
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Revoking frees the active slot for the same cell.
    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.71",
            &jar,
            true,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "LEAVE_CELL_ONLY",
                "reason": "po ponownym przeglądzie",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(body_json(response).await["action"], "LEAVE_CELL_ONLY");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn match_override_target_uses_the_alias_first_operator_policy(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.73",
        "override-policy-admin",
        "override policy admin password",
    )
    .await;

    insert_uke_site(
        &state.db,
        "uke:1111111111111111",
        "play",
        "LTE",
        "PERMIT-PLA",
        "SITE-PLA",
        52.2,
        21.0,
    )
    .await;
    insert_uke_site(
        &state.db,
        "uke:2222222222222222",
        "orange",
        "LTE",
        "PERMIT-ORA",
        "SITE-ORA",
        52.2,
        21.0,
    )
    .await;
    insert_uke_site(
        &state.db,
        "uke:3333333333333333",
        "play",
        "GSM-R",
        "PERMIT-GSR",
        "SITE-GSR",
        52.2,
        21.0,
    )
    .await;
    let cell_id = insert_cell(
        &state.db,
        "LTE:260:6:100:500",
        "LTE",
        Some(6),
        true,
        52.2,
        21.0,
    )
    .await;
    insert_ambiguous_cell(&state.db, cell_id, "play").await;

    // The built-in MNC 6 map says `play`: a different operator and an
    // isolated technology are both rejected before any row is written.
    for target in ["uke:2222222222222222", "uke:3333333333333333"] {
        let response = send(
            &app,
            request(
                Method::POST,
                OVERRIDES_URI,
                "198.51.100.73",
                &jar,
                true,
                Some(json!({
                    "cell_site_id": cell_id,
                    "action": "MATCH",
                    "target_site_key": target,
                    "reason": "test polityki",
                })),
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "an incompatible MATCH target must be rejected: {target}"
        );
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_match_overrides")
        .fetch_one(&state.db)
        .await
        .expect("override count");
    assert_eq!(rows, 0, "rejected targets must not write a row");

    // An active MCC 260 alias takes precedence over the built-in map, exactly
    // like the matcher: the orange site becomes the compatible target and the
    // built-in `play` site no longer is.
    sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key, is_active)
         VALUES (260, 6, 'orange', true)",
    )
    .execute(&state.db)
    .await
    .expect("active MCC 260 alias");

    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.73",
            &jar,
            true,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "MATCH",
                "target_site_key": "uke:1111111111111111",
                "reason": "test polityki",
            })),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the alias remaps MNC 6 to orange, so the play target is incompatible"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.73",
            &jar,
            true,
            Some(json!({
                "cell_site_id": cell_id,
                "action": "MATCH",
                "target_site_key": "uke:2222222222222222",
                "reason": "test polityki",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    assert_eq!(created["target_site_key"], "uke:2222222222222222");
    assert_eq!(created["action"], "MATCH");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn override_routes_are_admin_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(
        &state.db,
        "override-user",
        "override user password",
        Role::User,
        true,
    )
    .await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        "198.51.100.72",
        "override-user",
        "override user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    for uri in [AMBIGUOUS_URI, OVERRIDES_URI] {
        let response = send(
            &app,
            request(Method::GET, uri, "198.51.100.72", &jar, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "GET {uri}");
    }

    let response = send(
        &app,
        request(
            Method::POST,
            OVERRIDES_URI,
            "198.51.100.72",
            &jar,
            true,
            Some(json!({
                "cell_site_id": 1,
                "action": "LEAVE_CELL_ONLY",
                "reason": "one",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("{OVERRIDES_URI}/1"),
            "198.51.100.72",
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            AMBIGUOUS_URI,
            "198.51.100.72",
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

const OVERVIEW_URI: &str = "/api/v1/admin/bts/overview";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn overview_empty_database_reports_zero_counts_and_unknown_worker(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.80",
        "overview-empty-admin",
        "overview empty admin password",
    )
    .await;

    // Gate OpenCelliD only: the derived BTS source stays approved, and the
    // overview must report both source states independently.
    sqlx::query(
        "UPDATE source_catalog
            SET enabled = false, license_status = 'pending'
          WHERE key = 'OPENCELLID'",
    )
    .execute(&state.db)
    .await
    .expect("gate opencellid source");

    let response = send(
        &app,
        request(
            Method::GET,
            OVERVIEW_URI,
            "198.51.100.80",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["source"]["key"], "BTS_MATCH");
    assert_eq!(body["source"]["enabled"], true);
    assert_eq!(body["source"]["license_status"], "approved");

    assert_eq!(body["opencellid_source"]["key"], "OPENCELLID");
    assert_eq!(body["opencellid_source"]["enabled"], false);
    assert_eq!(body["opencellid_source"]["license_status"], "pending");

    assert_eq!(body["worker"]["worker"], "bts-matcher");
    assert_eq!(body["worker"]["status"], "UNKNOWN");
    assert_eq!(body["worker"]["enabled"], true);
    assert_eq!(body["worker"]["has_run"], false);
    assert!(body["worker"]["last_started_at"].is_null());
    assert!(body["worker"]["last_finished_at"].is_null());
    assert!(body["worker"]["last_success_at"].is_null());
    assert!(body["worker"]["last_error"].is_null());

    assert_eq!(body["counts"]["bts_canonical_sites"], 0);
    assert_eq!(body["counts"]["bts_matched_sites"], 0);
    assert_eq!(body["counts"]["bts_ambiguous_sites"], 0);
    assert_eq!(body["counts"]["opencellid_cells"], 0);
    assert_eq!(body["active_overrides"], 0);
    assert_eq!(body["active_operator_aliases"], 0);
    assert!(body["last_matcher_success_at"].is_null());
    assert!(body["last_matcher_failure_at"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn overview_reports_counts_and_last_matcher_run_error(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.81",
        "overview-admin",
        "overview admin password",
    )
    .await;

    // One UKE-only site (canonical), one matched site with an attached cell,
    // and one ambiguous cell site: canonical 3, matched 1, ambiguous 1.
    insert_uke_site(
        &state.db,
        "uke:aaaaaaaaaaaaaaaa",
        "play",
        "LTE",
        "PERMIT-OV1",
        "SITE-OV1",
        52.2,
        21.0,
    )
    .await;

    let matched_cell_id = insert_cell(
        &state.db,
        "LTE:260:6:100:400",
        "LTE",
        Some(6),
        true,
        52.2,
        21.0,
    )
    .await;
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              match_method, refreshed_at)
         VALUES ('uke:bbbbbbbbbbbbbbbb', 'play', 'UKE_PERMIT', 'MATCHED', 90,
                 'operator_tech_distance', now())",
    )
    .execute(&state.db)
    .await
    .expect("matched overview site");
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         VALUES ('uke:bbbbbbbbbbbbbbbb', 'OPENCELLID', $1, 90, 'operator_tech_distance')",
    )
    .bind(matched_cell_id)
    .execute(&state.db)
    .await
    .expect("matched overview member");

    let ambiguous_cell_id = insert_cell(
        &state.db,
        "LTE:260:6:100:401",
        "LTE",
        Some(6),
        true,
        52.2,
        21.0,
    )
    .await;
    insert_ambiguous_cell(&state.db, ambiguous_cell_id, "play").await;

    // An inactive physical cell must stay out of the OpenCelliD count.
    insert_cell(
        &state.db,
        "LTE:260:6:100:402",
        "LTE",
        Some(6),
        false,
        52.2,
        21.0,
    )
    .await;

    // Only active MCC 260 aliases are applied by the matcher and counted: an
    // active foreign-MCC row and an inactive MCC 260 row stay out. One active
    // and one revoked override.
    sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key, is_active)
         VALUES (260, 6, 'play', true), (262, 9, 'orange', true),
                (260, 12, 'plus', false)",
    )
    .execute(&state.db)
    .await
    .expect("overview aliases");
    sqlx::query(
        "INSERT INTO bts_match_overrides (cell_site_id, action, reason)
         VALUES ($1, 'LEAVE_CELL_ONLY', 'przegląd rano')",
    )
    .bind(ambiguous_cell_id)
    .execute(&state.db)
    .await
    .expect("active overview override");
    sqlx::query(
        "INSERT INTO bts_match_overrides
             (cell_site_id, action, target_site_key, reason, revoked_at)
         VALUES ($1, 'MATCH', 'uke:bbbbbbbbbbbbbbbb', 'stara decyzja', now())",
    )
    .bind(matched_cell_id)
    .execute(&state.db)
    .await
    .expect("revoked overview override");

    // The newest heartbeat is a failure carrying the matcher error; the run
    // history holds an earlier OK run and that FAILED run.
    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen, items_changed)
         VALUES ('bts-matcher', 'FAILED', 3600,
                 '2026-12-09T10:00:00Z', '2026-12-09T10:05:00Z',
                 '2026-12-08T10:05:00Z', 'matcher boom', 3, 1)",
    )
    .execute(&state.db)
    .await
    .expect("matcher heartbeat");
    sqlx::query(
        "INSERT INTO worker_runs (worker, started_at, finished_at, status, error)
         VALUES ('bts-matcher', '2026-12-08T10:00:00Z', '2026-12-08T10:04:00Z', 'OK', NULL),
                ('bts-matcher', '2026-12-09T10:00:00Z', '2026-12-09T10:05:00Z',
                 'FAILED', 'matcher boom')",
    )
    .execute(&state.db)
    .await
    .expect("matcher runs");

    let response = send(
        &app,
        request(
            Method::GET,
            OVERVIEW_URI,
            "198.51.100.81",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["source"]["enabled"], true);
    assert_eq!(body["source"]["license_status"], "approved");

    assert_eq!(body["opencellid_source"]["key"], "OPENCELLID");
    assert_eq!(body["opencellid_source"]["enabled"], true);
    assert_eq!(body["opencellid_source"]["license_status"], "approved");

    assert_eq!(body["worker"]["status"], "FAILED");
    assert_eq!(body["worker"]["has_run"], true);
    assert_eq!(body["worker"]["last_error"], "matcher boom");
    assert!(
        body["worker"]["last_finished_at"]
            .as_str()
            .expect("last finished")
            .starts_with("2026-12-09T10:05:00"),
        "last_finished_at is the newest heartbeat finish: {body}"
    );
    assert!(
        body["worker"]["last_success_at"]
            .as_str()
            .expect("worker last success")
            .starts_with("2026-12-08T10:05:00"),
        "worker last_success_at mirrors the heartbeat: {body}"
    );

    assert!(
        body["last_matcher_success_at"]
            .as_str()
            .expect("matcher success")
            .starts_with("2026-12-08T10:04:00"),
        "last matcher success is the newest finished OK run: {body}"
    );
    assert!(
        body["last_matcher_failure_at"]
            .as_str()
            .expect("matcher failure")
            .starts_with("2026-12-09T10:05:00"),
        "last matcher failure is the newest finished FAILED run: {body}"
    );

    assert_eq!(body["counts"]["bts_canonical_sites"], 3);
    assert_eq!(body["counts"]["bts_matched_sites"], 1);
    assert_eq!(body["counts"]["bts_ambiguous_sites"], 1);
    assert_eq!(body["counts"]["opencellid_cells"], 2);
    assert_eq!(body["active_overrides"], 1);
    assert_eq!(body["active_operator_aliases"], 1);

    let serialized = body.to_string();
    assert!(
        !serialized.contains("external_id") && !serialized.contains("\"raw\""),
        "the overview must not expose raw source fields: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn overview_is_admin_only_and_get_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.82",
        "overview-guard-admin",
        "overview guard admin password",
    )
    .await;

    seed_user(
        &state.db,
        "overview-user",
        "overview user password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        "198.51.100.83",
        "overview-user",
        "overview user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            OVERVIEW_URI,
            "198.51.100.83",
            &user_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            OVERVIEW_URI,
            "198.51.100.83",
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // The overview is read-only: even an admin POST (with CSRF) is refused.
    let response = send(
        &app,
        request(
            Method::POST,
            OVERVIEW_URI,
            "198.51.100.82",
            &jar,
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    let response = send(
        &app,
        request(
            Method::GET,
            OVERVIEW_URI,
            "198.51.100.82",
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}
