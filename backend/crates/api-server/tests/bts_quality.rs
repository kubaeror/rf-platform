//! D15 BTS quality endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_quality -- --ignored`
//!
//! The quality snapshot is current-only and read-only: totals, D15 ratios,
//! confidence buckets, location-delta buckets, freshness and the newest
//! `bts-matcher` runs. An empty derived layer answers with zeros and every
//! fixed bucket instead of a 404/500, and gating `BTS_MATCH` never empties the
//! snapshot itself.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const QUALITY_URI: &str = "/api/v1/admin/bts/quality";

const OPENCELLID_ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";

/// One derived canonical site. `refreshed_at` is always "now" so freshness
/// assertions only depend on the explicitly seeded source freshness.
async fn insert_site(pool: &PgPool, site_key: &str, match_state: &str, confidence: i16) {
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              match_method, refreshed_at)
         VALUES ($1, 'play', 'UKE_PERMIT', $2, $3, 'test', now())",
    )
    .bind(site_key)
    .bind(match_state)
    .bind(confidence)
    .execute(pool)
    .await
    .expect("bts site row");
}

/// One raw UKE permit plus its derived `bts_site_members` row.
async fn insert_uke_member(pool: &PgPool, site_key: &str, lat: f64, lon: f64) {
    let business_key = format!("{site_key:0<64}");
    let row_hash = format!("{site_key:0<64}");
    let network_site_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO network_sites
             (business_key, source_type, permit_number, network_type, site_ref,
              location, status, source_dataset, source_url, source_license,
              retrieved_at, row_hash)
         VALUES ($1, 'UKE_RRL', $2, 'LTE', $2,
                 ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography,
                 'ACTIVE'::station_status, 'RRL', 'https://example.test/rrl',
                 'CC BY 4.0', now(), $5)
         RETURNING id",
    )
    .bind(business_key)
    .bind(site_key)
    .bind(lat)
    .bind(lon)
    .bind(row_hash)
    .fetch_one(pool)
    .await
    .expect("uke network site row");

    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, network_site_id, confidence, match_method)
         VALUES ($1, 'UKE', $2, 100, 'test')",
    )
    .bind(site_key)
    .bind(network_site_id)
    .execute(pool)
    .await
    .expect("uke member");
}

/// One raw OpenCelliD cell. `updated_secs_ago` seeds the observation age;
/// `None` leaves `updated_at` null so `fetched_at` is the freshness fallback.
async fn insert_cell(
    pool: &PgPool,
    external_id: &str,
    active: bool,
    updated_secs_ago: Option<i32>,
    location: Option<(f64, f64)>,
) -> i64 {
    let (lat, lon) = match location {
        Some((lat, lon)) => (Some(lat), Some(lon)),
        None => (None, None),
    };

    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location, active,
              license, attribution, fetched_at, updated_at)
         VALUES ('OPENCELLID', $1, 'LTE', 260, 6, 100, 200,
                 CASE WHEN $2::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($3, $2), 4326)::geography END,
                 $4, 'CC BY-SA 4.0', $5, now(),
                 CASE WHEN $6::int IS NULL THEN NULL
                      ELSE now() - ($6::int * interval '1 second') END)
         RETURNING id",
    )
    .bind(external_id)
    .bind(lat)
    .bind(lon)
    .bind(active)
    .bind(OPENCELLID_ATTRIBUTION)
    .bind(updated_secs_ago)
    .fetch_one(pool)
    .await
    .expect("cell site row")
}

/// One raw OpenCelliD cell projected `distance_m` metres north of the shared
/// UKE point `(21.0, 52.2)`. The geography overload of `ST_Project` takes
/// metres and the stored column stays `geography(Point,4326)`.
async fn insert_cell_at_distance(pool: &PgPool, external_id: &str, distance_m: f64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location, active,
              license, attribution, fetched_at, updated_at)
         VALUES ('OPENCELLID', $1, 'LTE', 260, 6, 100, 200,
                 ST_Project(ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, $2, 0),
                 true, 'CC BY-SA 4.0', $3, now(), now())
         RETURNING id",
    )
    .bind(external_id)
    .bind(distance_m)
    .bind(OPENCELLID_ATTRIBUTION)
    .fetch_one(pool)
    .await
    .expect("projected cell site row")
}

async fn insert_cell_member(pool: &PgPool, site_key: &str, cell_site_id: i64) {
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         VALUES ($1, 'OPENCELLID', $2, 90, 'test')",
    )
    .bind(site_key)
    .bind(cell_site_id)
    .execute(pool)
    .await
    .expect("opencellid member");
}

fn ratio(body: &Value, field: &str) -> f64 {
    body["ratios"][field]
        .as_f64()
        .unwrap_or_else(|| panic!("ratio {field} must be a number: {body}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_empty_layer_returns_zero_totals_all_buckets_and_stale_freshness(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.90",
        "quality-empty-admin",
        "quality empty admin password",
    )
    .await;

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.90", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    for field in [
        "canonical_sites",
        "matched_sites",
        "ambiguous_sites",
        "uke_only_sites",
        "opencellid_only_sites",
        "opencellid_cells_active",
    ] {
        assert_eq!(
            body["totals"][field], 0,
            "an empty layer must return zero totals: {field}"
        );
    }

    for field in [
        "matched_pct",
        "ambiguous_pct",
        "unmatched_pct",
        "uke_only_pct",
        "opencellid_only_pct",
    ] {
        assert_eq!(
            body["ratios"][field].as_f64(),
            Some(0.0),
            "an empty layer must return every ratio as 0.0: {field}"
        );
    }

    for field in [
        "under_20",
        "from_20_to_39",
        "from_40_to_59",
        "from_60_to_79",
        "from_80_to_100",
    ] {
        assert_eq!(
            body["confidence"][field], 0,
            "an empty layer must return every confidence bucket: {field}"
        );
    }

    for field in [
        "under_100_m",
        "from_100_to_499_m",
        "from_500_to_999_m",
        "at_least_1000_m",
        "unknown",
    ] {
        assert_eq!(
            body["location_delta"][field], 0,
            "an empty layer must return every location-delta bucket: {field}"
        );
    }

    assert!(body["freshness"]["bts_refreshed_at"].is_null());
    assert_eq!(body["freshness"]["bts_stale"], true);
    assert_eq!(body["freshness"]["bts_stale_after_secs"], 7200);
    assert!(body["freshness"]["opencellid_last_success_at"].is_null());
    assert_eq!(body["freshness"]["opencellid_stale"], true);
    assert_eq!(body["freshness"]["opencellid_stale_cells"], 0);
    assert_eq!(
        body["recent_runs"].as_array().expect("recent runs").len(),
        0
    );

    let serialized = body.to_string();
    assert!(
        !serialized.contains("\"raw\""),
        "the quality snapshot must not expose raw source fields: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_reports_totals_ratios_and_stale_opencellid_cells(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.91",
        "quality-totals-admin",
        "quality totals admin password",
    )
    .await;

    for (site_key, match_state) in [
        ("uke:aaaaaaaaaaaaaaaa", "MATCHED"),
        ("uke:bbbbbbbbbbbbbbbb", "MATCHED"),
        ("cell:100002", "AMBIGUOUS"),
        ("uke:cccccccccccccccc", "UKE_ONLY"),
        ("cell:100003", "OPENCELLID_ONLY"),
    ] {
        insert_site(&state.db, site_key, match_state, 90).await;
    }

    // Two old active observations, one fresh active observation, and one
    // inactive old row that must never be counted.
    insert_cell(
        &state.db,
        "LTE:260:6:100:900",
        true,
        Some(0),
        Some((52.2, 21.0)),
    )
    .await;
    insert_cell(
        &state.db,
        "LTE:260:6:100:901",
        true,
        Some(7200),
        Some((52.2, 21.0)),
    )
    .await;
    insert_cell(
        &state.db,
        "LTE:260:6:100:902",
        true,
        Some(7200),
        Some((52.2, 21.0)),
    )
    .await;
    insert_cell(
        &state.db,
        "LTE:260:6:100:903",
        false,
        Some(7200),
        Some((52.2, 21.0)),
    )
    .await;

    sqlx::query(
        "UPDATE source_freshness SET stale_after_secs = 3600 WHERE source_key = 'OPENCELLID'",
    )
    .execute(&state.db)
    .await
    .expect("opencellid stale window");
    // D15 must report the raw gate, not empty itself when BTS_MATCH is off.
    sqlx::query(
        "UPDATE source_catalog
            SET enabled = false, license_status = 'pending'
          WHERE key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("gate BTS_MATCH source");

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.91", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["totals"]["canonical_sites"], 5);
    assert_eq!(body["totals"]["matched_sites"], 2);
    assert_eq!(body["totals"]["ambiguous_sites"], 1);
    assert_eq!(body["totals"]["uke_only_sites"], 1);
    assert_eq!(body["totals"]["opencellid_only_sites"], 1);
    assert_eq!(body["totals"]["opencellid_cells_active"], 3);

    assert_eq!(ratio(&body, "matched_pct"), 40.0);
    assert_eq!(ratio(&body, "ambiguous_pct"), 20.0);
    assert_eq!(ratio(&body, "uke_only_pct"), 20.0);
    assert_eq!(ratio(&body, "opencellid_only_pct"), 20.0);
    assert_eq!(ratio(&body, "unmatched_pct"), 40.0);

    assert_eq!(body["source"]["key"], "BTS_MATCH");
    assert_eq!(body["source"]["enabled"], false);
    assert_eq!(body["source"]["license_status"], "pending");
    assert_eq!(body["opencellid_source"]["key"], "OPENCELLID");
    assert_eq!(body["opencellid_source"]["enabled"], true);
    assert_eq!(body["opencellid_source"]["license_status"], "approved");

    assert!(body["freshness"]["bts_refreshed_at"].is_string());
    assert_eq!(body["freshness"]["bts_stale"], false);
    assert_eq!(body["freshness"]["opencellid_stale"], true);
    assert_eq!(body["freshness"]["opencellid_stale_cells"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_confidence_buckets_use_integer_boundaries(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.92",
        "quality-confidence-admin",
        "quality confidence admin password",
    )
    .await;

    for (index, confidence) in [19, 20, 39, 40, 79, 80, 100].into_iter().enumerate() {
        let site_key = format!("uke:{index:016x}");
        insert_site(&state.db, &site_key, "MATCHED", confidence).await;
    }

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.92", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["confidence"]["under_20"], 1);
    assert_eq!(body["confidence"]["from_20_to_39"], 2);
    assert_eq!(body["confidence"]["from_40_to_59"], 1);
    assert_eq!(body["confidence"]["from_60_to_79"], 1);
    assert_eq!(body["confidence"]["from_80_to_100"], 2);

    // No members: every matched site has an unknown location delta.
    assert_eq!(body["location_delta"]["under_100_m"], 0);
    assert_eq!(body["location_delta"]["from_100_to_499_m"], 0);
    assert_eq!(body["location_delta"]["from_500_to_999_m"], 0);
    assert_eq!(body["location_delta"]["at_least_1000_m"], 0);
    assert_eq!(body["location_delta"]["unknown"], 7);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_location_delta_uses_nearest_member_pair_and_marks_missing_points_unknown(
    pool: PgPool,
) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.93",
        "quality-delta-admin",
        "quality delta admin password",
    )
    .await;

    for (index, distance_m) in [99.0, 101.0, 499.0, 501.0, 999.0, 1001.0]
        .into_iter()
        .enumerate()
    {
        let site_key = format!("uke:{index:016x}");
        insert_site(&state.db, &site_key, "MATCHED", 90).await;
        insert_uke_member(&state.db, &site_key, 52.2, 21.0).await;
        let cell_id = insert_cell_at_distance(
            &state.db,
            &format!("LTE:260:6:100:{}", 1000 + index),
            distance_m,
        )
        .await;
        insert_cell_member(&state.db, &site_key, cell_id).await;
    }

    // A matched cell-only site without a usable point is `unknown`.
    let unknown_key = "cell:1099";
    insert_site(&state.db, unknown_key, "MATCHED", 90).await;
    let unknown_cell = insert_cell(&state.db, "LTE:260:6:100:1099", true, Some(0), None).await;
    insert_cell_member(&state.db, unknown_key, unknown_cell).await;

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.93", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["location_delta"]["under_100_m"], 1);
    assert_eq!(body["location_delta"]["from_100_to_499_m"], 2);
    assert_eq!(body["location_delta"]["from_500_to_999_m"], 2);
    assert_eq!(body["location_delta"]["at_least_1000_m"], 1);
    assert_eq!(body["location_delta"]["unknown"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_location_delta_uses_the_nearest_cell_point(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.94",
        "quality-nearest-admin",
        "quality nearest admin password",
    )
    .await;

    let site_key = "uke:aaaaaaaaaaaaaaaa";
    insert_site(&state.db, site_key, "MATCHED", 90).await;
    insert_uke_member(&state.db, site_key, 52.2, 21.0).await;
    let near = insert_cell_at_distance(&state.db, "LTE:260:6:100:1200", 50.0).await;
    let far = insert_cell_at_distance(&state.db, "LTE:260:6:100:1201", 800.0).await;
    insert_cell_member(&state.db, site_key, near).await;
    insert_cell_member(&state.db, site_key, far).await;

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.94", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    // The nearest pair wins; this is not a count over every cell member.
    assert_eq!(body["location_delta"]["under_100_m"], 1);
    assert_eq!(body["location_delta"]["from_100_to_499_m"], 0);
    assert_eq!(body["location_delta"]["from_500_to_999_m"], 0);
    assert_eq!(body["location_delta"]["at_least_1000_m"], 0);
    assert_eq!(body["location_delta"]["unknown"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_recent_runs_are_newest_ten_with_duration_and_bounded_error(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.95",
        "quality-runs-admin",
        "quality runs admin password",
    )
    .await;

    for index in 0..12 {
        let started_at = format!("2026-12-01T00:{index:02}:00Z");
        let finished_at = if index == 11 {
            Some("2026-12-01T00:12:00Z".to_string())
        } else {
            Some(started_at.clone())
        };
        let status = if index == 10 { "FAILED" } else { "OK" };
        let error = (index == 10).then(|| "e".repeat(600));

        sqlx::query(
            "INSERT INTO worker_runs
                 (worker, started_at, finished_at, status, items_seen, items_changed, error)
             VALUES ('bts-matcher', $1::timestamptz, $2::timestamptz, $3, 120, 98, $4)",
        )
        .bind(started_at)
        .bind(finished_at)
        .bind(status)
        .bind(error)
        .execute(&state.db)
        .await
        .expect("worker run row");
    }

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.95", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    let runs = body["recent_runs"].as_array().expect("recent runs");
    assert_eq!(runs.len(), 10, "the newest ten runs are listed");

    assert_eq!(runs[0]["started_at"], "2026-12-01T00:11:00Z");
    assert_eq!(runs[0]["status"], "OK");
    assert_eq!(runs[0]["finished_at"], "2026-12-01T00:12:00Z");
    assert_eq!(runs[0]["duration_ms"], 60000);
    assert_eq!(runs[0]["items_seen"], 120);
    assert_eq!(runs[0]["items_changed"], 98);
    assert!(runs[0]["error"].is_null());

    // The run just below the newest carries a 600-character error; SQL keeps
    // the first 500 characters.
    assert_eq!(runs[1]["status"], "FAILED");
    assert_eq!(
        runs[1]["error"]
            .as_str()
            .expect("bounded error string")
            .chars()
            .count(),
        500
    );

    // The limit is strictly the newest ten: minute 2 is the oldest listed.
    assert_eq!(runs[9]["started_at"], "2026-12-01T00:02:00Z");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quality_is_admin_only_and_get_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            QUALITY_URI,
            "198.51.100.96",
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    seed_user(
        &state.db,
        "quality-user",
        "quality user password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        "198.51.100.97",
        "quality-user",
        "quality user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            QUALITY_URI,
            "198.51.100.97",
            &user_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let (jar, _admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        "198.51.100.98",
        "quality-guard-admin",
        "quality guard admin password",
    )
    .await;

    // The read-only route must not accept a body, even with a valid CSRF token.
    let response = send(
        &app,
        request(
            Method::POST,
            QUALITY_URI,
            "198.51.100.98",
            &jar,
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    let response = send(
        &app,
        request(Method::GET, QUALITY_URI, "198.51.100.98", &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}
