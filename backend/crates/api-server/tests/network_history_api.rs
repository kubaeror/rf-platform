//! Wave 7 network history changes, trends and watchlist API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_history_api -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use chrono::Duration;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::AppState;

use common::network_history::{
    AS_OF_HISTORY_MESSAGE, CHANGES, COVERAGE_MEDIAN_NOTICE, HISTORY_NOTICE, SECRET_EMAIL,
    SECRET_LON, SECRET_PHONE, SRC_A, SRC_B, TRENDS, WATCHLIST, assert_no_forbidden_history_payload,
    date_string, get, get_json, insert_watchdog, insert_watchlist_row, login_existing_user,
    login_user, query_uri, seed_history, send_json, watchlist_body,
};

const IP_AUTH: &str = "198.51.100.151";
const IP_CHANGES: &str = "198.51.100.152";
const IP_TRENDS: &str = "198.51.100.153";
const IP_OWNER: &str = "198.51.100.154";
const IP_OTHER: &str = "198.51.100.155";

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected, "unexpected keys in {value}");
}

fn item_ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("item id"))
        .collect()
}

fn find_item(body: &Value, id: i64) -> &Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"].as_i64() == Some(id))
        .unwrap_or_else(|| panic!("missing item id {id}: {body}"))
}

async fn expect_error(
    app: &Router,
    uri: &str,
    jar: &common::CookieJar,
    ip: &str,
    expected_status: StatusCode,
    expected_code: &str,
    context: &str,
) -> Value {
    let response = get(app, uri, jar, ip).await;
    let status = response.status();
    let body = common::body_json(response).await;
    assert_eq!(status, expected_status, "{context}: {body}");
    assert_eq!(
        body["error"]["code"], expected_code,
        "{context}: unexpected error body {body}"
    );
    body
}

#[allow(clippy::too_many_arguments)]
async fn expect_send_error(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &common::CookieJar,
    ip: &str,
    with_csrf: bool,
    body: Option<Value>,
    expected_status: StatusCode,
    expected_code: &str,
    context: &str,
) -> Value {
    let response = send_json(app, method, uri, jar, ip, with_csrf, body).await;
    let status = response.status();
    let value = common::body_json(response).await;
    assert_eq!(status, expected_status, "{context}: {value}");
    assert_eq!(
        value["error"]["code"], expected_code,
        "{context}: unexpected error body {value}"
    );
    value
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_endpoints_require_auth_csrf_and_no_store(pool: PgPool) {
    let state: AppState = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();

    for uri in [CHANGES, TRENDS, WATCHLIST] {
        let response = get(&app, uri, &anonymous, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = common::body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let response = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &anonymous,
        IP_AUTH,
        false,
        Some(watchlist_body(Uuid::nil())),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let response = send_json(
        &app,
        Method::DELETE,
        &format!("{WATCHLIST}/1"),
        &anonymous,
        IP_AUTH,
        false,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let (_state, app, jar, _user_id) = login_user(
        &pool,
        IP_AUTH,
        "network-history-auth-user",
        "network history auth password",
    )
    .await;

    for uri in [CHANGES, TRENDS, WATCHLIST] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{uri}"
        );
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/json"),
            "{uri}"
        );
        let body = common::body_json(response).await;
        assert_no_forbidden_history_payload(&body);
    }
    let watchlist = get_json(&app, WATCHLIST, &jar, IP_AUTH).await;
    assert_eq!(watchlist, json!([]));

    // POST and DELETE mutations require the CSRF header.
    let response = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &jar,
        IP_AUTH,
        false,
        Some(watchlist_body(Uuid::nil())),
    )
    .await;
    let status = response.status();
    let body = common::body_json(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");

    let response = send_json(
        &app,
        Method::DELETE,
        &format!("{WATCHLIST}/1"),
        &jar,
        IP_AUTH,
        false,
        None,
    )
    .await;
    let status = response.status();
    let body = common::body_json(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_changes_filters_pagination_sorting_and_safe_payload(pool: PgPool) {
    let (_state, app, jar, _user_id) = login_user(
        &pool,
        IP_CHANGES,
        "network-changes-user",
        "network changes password",
    )
    .await;
    let fx = seed_history(&pool).await;
    let today = fx.today;

    let body = get_json(&app, CHANGES, &jar, IP_CHANGES).await;
    assert_no_forbidden_history_payload(&body);
    assert_keys(&body, &["items", "limit", "offset", "total"]);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(body["total"], 6);
    assert_eq!(
        item_ids(&body),
        vec![
            fx.change_route_updated,
            fx.change_tie_newer,
            fx.change_tie_older,
            fx.change_route_same_date,
            fx.change_route_created,
            fx.change_ixp_nested,
        ],
        "default changes ordering must be snapshot_date DESC, created_at DESC, id DESC"
    );

    let route_updated = find_item(&body, fx.change_route_updated);
    assert_keys(
        route_updated,
        &[
            "after",
            "before",
            "change_kind",
            "changed_fields",
            "created_at",
            "entity_id",
            "entity_key",
            "entity_type",
            "id",
            "snapshot_date",
            "source_key",
        ],
    );
    assert_eq!(route_updated["entity_type"], "ROUTE");
    assert_eq!(route_updated["entity_id"], 1001);
    assert_eq!(route_updated["entity_key"], "1001");
    assert_eq!(route_updated["source_key"], SRC_A);
    assert_eq!(route_updated["change_kind"], "UPDATED");
    assert_eq!(
        route_updated["changed_fields"],
        json!(["capacity_gbps", "status"])
    );
    assert_eq!(
        route_updated["before"],
        json!({"capacity_gbps": 400.0, "status": "ACTIVE"})
    );
    assert_eq!(
        route_updated["after"],
        json!({
            "capacity_gbps": 500.0,
            "status": "ACTIVE",
            "owners": ["Operator A"]
        })
    );
    let rendered = serde_json::to_string(route_updated).expect("serialize event");
    for forbidden in [SECRET_EMAIL, SECRET_PHONE] {
        assert!(
            !rendered.contains(forbidden),
            "route event leaked {forbidden}: {rendered}"
        );
    }

    let ixp_event = find_item(&body, fx.change_ixp_nested);
    assert_eq!(ixp_event["entity_type"], "IXP");
    assert_eq!(ixp_event["source_key"], SRC_B);
    assert_eq!(ixp_event["entity_key"], "ixp-test-1");
    assert_eq!(ixp_event["before"], json!({"port_count": 10}));
    assert_eq!(
        ixp_event["after"],
        json!({
            "port_count": 20,
            "stats": {"has_location": true, "location_precision": "CITY"}
        })
    );
    let rendered = serde_json::to_string(&body).expect("serialize page");
    for forbidden in [
        "pending-city",
        "disabled-fac",
        "64500",
        SECRET_LON,
        "address",
        "postcode",
    ] {
        assert!(
            !rendered.contains(forbidden),
            "changes response leaked {forbidden}: {rendered}"
        );
    }

    // Filters: entity_type is normalized case-insensitively; entity_key is
    // trimmed and matched exactly.
    let uri = query_uri(
        CHANGES,
        &[("entity_type", " route "), ("entity_key", "1001")],
    );
    let filtered = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_no_forbidden_history_payload(&filtered);
    assert_eq!(filtered["total"], 2);
    assert_eq!(
        item_ids(&filtered),
        vec![fx.change_route_updated, fx.change_route_created]
    );

    let uri = query_uri(
        CHANGES,
        &[("entity_type", "IXP"), ("entity_key", "ixp-test-1")],
    );
    let filtered = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(item_ids(&filtered), vec![fx.change_ixp_nested]);

    let uri = query_uri(CHANGES, &[("entity_key", "tie-1")]);
    let filtered = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(item_ids(&filtered), vec![fx.change_tie_older]);

    let uri = query_uri(CHANGES, &[("entity_key", " ")]);
    let blank_key = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_eq!(blank_key["total"], 6);

    let uri = query_uri(CHANGES, &[("entity_key", "no-such-key")]);
    let empty = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_no_forbidden_history_payload(&empty);
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"], json!([]));

    // Pagination.
    let uri = query_uri(CHANGES, &[("limit", "2"), ("offset", "1")]);
    let page = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_eq!(page["total"], 6);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["offset"], 1);
    assert_eq!(
        item_ids(&page),
        vec![fx.change_tie_newer, fx.change_tie_older]
    );

    // Explicit range includes the 200-day-old event and still excludes hidden
    // pending/disabled/consent sources.
    let from = date_string(today - Duration::days(365));
    let to = date_string(today);
    let uri = query_uri(CHANGES, &[("from", &from), ("to", &to)]);
    let ranged = get_json(&app, &uri, &jar, IP_CHANGES).await;
    assert_no_forbidden_history_payload(&ranged);
    assert_eq!(ranged["total"], 7);
    assert_eq!(
        item_ids(&ranged).last().copied(),
        Some(fx.change_old),
        "older explicit-range event must be included last"
    );
    let all_ids = item_ids(&ranged);
    for hidden in [fx.change_pending, fx.change_disabled, fx.change_consent] {
        assert!(!all_ids.contains(&hidden), "hidden event {hidden} leaked");
    }

    // Query validation: all rejected with 400 bad_request.
    let too_long = "k".repeat(129);
    let from_future = date_string(today + Duration::days(1));
    let range_731 = date_string(today - Duration::days(731));
    let invalid_uris = [
        query_uri(CHANGES, &[("entity_type", "BOGUS")]),
        query_uri(CHANGES, &[("entity_key", &too_long)]),
        query_uri(CHANGES, &[("entity_key", "bad@key")]),
        query_uri(CHANGES, &[("entity_key", "bad\u{0007}key")]),
        query_uri(CHANGES, &[("limit", "0")]),
        query_uri(CHANGES, &[("limit", "201")]),
        query_uri(CHANGES, &[("limit", "abc")]),
        query_uri(CHANGES, &[("offset", "-1")]),
        query_uri(CHANGES, &[("offset", "abc")]),
        query_uri(CHANGES, &[("from", "not-a-date")]),
        query_uri(CHANGES, &[("to", "2026-13-01")]),
        query_uri(CHANGES, &[("from", &from_future), ("to", &to)]),
        query_uri(CHANGES, &[("from", &range_731), ("to", &to)]),
        query_uri(CHANGES, &[("as_of", "2026-01-01")]),
    ];
    for uri in invalid_uris {
        expect_error(
            &app,
            &uri,
            &jar,
            IP_CHANGES,
            StatusCode::BAD_REQUEST,
            "bad_request",
            &uri,
        )
        .await;
    }

    let as_of = query_uri(CHANGES, &[("as_of", "2026-01-01")]);
    let body = expect_error(
        &app,
        &as_of,
        &jar,
        IP_CHANGES,
        StatusCode::BAD_REQUEST,
        "bad_request",
        "changes as_of",
    )
    .await;
    assert_eq!(body["error"]["message"], AS_OF_HISTORY_MESSAGE);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_trends_series_ordering_limits_and_safe_payload(pool: PgPool) {
    let (_state, app, jar, _user_id) = login_user(
        &pool,
        IP_TRENDS,
        "network-trends-user",
        "network trends password",
    )
    .await;
    let fx = seed_history(&pool).await;
    let today = fx.today;

    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "PL"),
        ],
    );
    let body = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_no_forbidden_history_payload(&body);
    assert_keys(
        &body,
        &[
            "available",
            "from",
            "gated",
            "generated_at",
            "metrics",
            "notices",
            "to",
        ],
    );
    assert_eq!(body["available"], true);
    assert_eq!(body["gated"], false);
    let notices = body["notices"].as_array().expect("notices");
    assert!(
        notices.iter().any(|notice| notice == HISTORY_NOTICE),
        "history notice missing: {body}"
    );
    let metrics = body["metrics"].as_array().expect("metrics");
    assert_eq!(metrics.len(), 1);
    let series = &metrics[0];
    assert_keys(
        series,
        &["entity_key", "entity_type", "metric", "points", "unit"],
    );
    assert_eq!(series["metric"], "routes_active");
    assert_eq!(series["entity_type"], "COUNTRY");
    assert_eq!(series["entity_key"], "PL");
    assert_eq!(series["unit"], "count");
    let points = series["points"].as_array().expect("points");
    let periods: Vec<&str> = points
        .iter()
        .map(|point| point["period_date"].as_str().expect("period_date"))
        .collect();
    assert_eq!(
        periods,
        vec![
            date_string(today - Duration::days(60)),
            date_string(today - Duration::days(30)),
            date_string(today - Duration::days(1)),
        ]
    );
    let values: Vec<f64> = points
        .iter()
        .map(|point| point["value"].as_f64().expect("value"))
        .collect();
    assert_eq!(values, vec![10.0, 12.0, 15.0]);

    // Explicit range restricts points and echoes dates.
    let from = date_string(today - Duration::days(31));
    let to = date_string(today);
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_key", "PL"),
            ("from", &from),
            ("to", &to),
        ],
    );
    let ranged = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(ranged["from"], from);
    assert_eq!(ranged["to"], to);
    let points = ranged["metrics"][0]["points"].as_array().expect("points");
    assert_eq!(points.len(), 2);
    assert_eq!(
        points[0]["period_date"],
        date_string(today - Duration::days(30))
    );
    assert_eq!(points[1]["value"], 15.0);

    // Explicit long range includes the 400-day-old bandwidth point, ascending.
    let from = date_string(today - Duration::days(450));
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "country_bandwidth_mbps"),
            ("entity_key", "PL"),
            ("from", &from),
            ("to", &to),
        ],
    );
    let bandwidth = get_json(&app, &uri, &jar, IP_TRENDS).await;
    let series = &bandwidth["metrics"][0];
    assert_eq!(series["unit"], "Mbps");
    let points = series["points"].as_array().expect("points");
    assert_eq!(points.len(), 2);
    assert_eq!(points[0]["value"], 900.0);
    assert_eq!(points[1]["value"], 1234.5);

    // Coverage series is a median of LAU units and carries the explicit notice.
    let uri = query_uri(
        TRENDS,
        &[("metric", "coverage_gigabit_pct"), ("entity_key", "PL")],
    );
    let coverage = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(coverage["metrics"][0]["unit"], "percent_median_units");
    let notices = coverage["notices"].as_array().expect("notices");
    assert!(notices.iter().any(|notice| notice == HISTORY_NOTICE));
    assert!(
        notices
            .iter()
            .any(|notice| notice == COVERAGE_MEDIAN_NOTICE),
        "coverage notice missing: {coverage}"
    );

    // Case-insensitive metric/entity_type filters normalize to canonical forms.
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "ROUTES_ACTIVE"),
            ("entity_type", "country"),
            ("entity_key", "DE"),
        ],
    );
    let normalized = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(normalized["metrics"][0]["metric"], "routes_active");
    assert_eq!(normalized["metrics"][0]["entity_key"], "DE");
    assert_eq!(normalized["metrics"][0]["points"][0]["value"], 7.0);

    // IXP and city entity types.
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "declared_ixp_speed_mbps"),
            ("entity_type", "IXP"),
            ("entity_key", "ixp-test-1"),
        ],
    );
    let ixp = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(ixp["metrics"][0]["unit"], "Gbps");
    assert_eq!(ixp["metrics"][0]["points"][0]["value"], 10000.0);

    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "measured_median_download_mbps"),
            ("entity_type", "CITY"),
            ("entity_key", "pl:test"),
        ],
    );
    let city = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(city["metrics"][0]["unit"], "Mbps");
    assert_eq!(city["metrics"][0]["points"][0]["value"], 250.5);

    // Series cap: 20 sorted series max.
    let uri = query_uri(TRENDS, &[("metric", "landings_external")]);
    let capped = get_json(&app, &uri, &jar, IP_TRENDS).await;
    let metrics = capped["metrics"].as_array().expect("metrics");
    assert_eq!(metrics.len(), 20);
    let first = metrics.first().expect("first series");
    let last = metrics.last().expect("last series");
    assert_eq!(first["entity_key"], "S01");
    assert_eq!(last["entity_key"], "S20");
    let keys: Vec<&str> = metrics
        .iter()
        .map(|series| series["entity_key"].as_str().expect("entity_key"))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);

    // Unfiltered response also respects the 20-series cap.
    let all = get_json(&app, TRENDS, &jar, IP_TRENDS).await;
    assert!(all["metrics"].as_array().expect("metrics").len() <= 20);

    // Exact 730-day range accepted, 731-day range rejected; per-series point
    // cap keeps the latest 730 points ascending.
    let max_from = date_string(today - Duration::days(730));
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "landings_active"),
            ("entity_key", "MAXPTS"),
            ("from", &max_from),
            ("to", &to),
        ],
    );
    let max_points = get_json(&app, &uri, &jar, IP_TRENDS).await;
    let points = max_points["metrics"][0]["points"]
        .as_array()
        .expect("points");
    assert_eq!(points.len(), 730);
    assert_eq!(
        points.first().expect("first")["period_date"],
        date_string(today - Duration::days(729))
    );
    assert_eq!(
        points.last().expect("last")["period_date"],
        date_string(today)
    );
    let periods: Vec<&str> = points
        .iter()
        .map(|point| point["period_date"].as_str().expect("period_date"))
        .collect();
    let mut sorted_periods = periods.clone();
    sorted_periods.sort_unstable();
    assert_eq!(periods, sorted_periods);

    // Hidden pending/disabled/consent/inactive points are never returned.
    for entity_key in ["pending-fr", "disabled-es", "consent-pt", "inactive-it"] {
        let uri = query_uri(
            TRENDS,
            &[
                ("metric", "routes_active"),
                ("entity_type", "COUNTRY"),
                ("entity_key", entity_key),
            ],
        );
        let hidden = get_json(&app, &uri, &jar, IP_TRENDS).await;
        assert_no_forbidden_history_payload(&hidden);
        assert_eq!(hidden["available"], false, "{entity_key}");
        assert_eq!(hidden["gated"], false, "{entity_key}");
        assert_eq!(hidden["metrics"], json!([]), "{entity_key}");
    }

    // A filter that matches nothing reports available=false while approved
    // trend sources still exist (gated=false).
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "UNKNOWN"),
        ],
    );
    let missing = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(missing["available"], false);
    assert_eq!(missing["gated"], false);
    assert_eq!(missing["metrics"], json!([]));
    assert!(
        missing["notices"]
            .as_array()
            .expect("notices")
            .iter()
            .any(|notice| notice == HISTORY_NOTICE)
    );

    // Validation.
    let too_long = "k".repeat(129);
    let range_731 = date_string(today - Duration::days(731));
    let range_730 = date_string(today - Duration::days(730));
    let range_731_from = date_string(today - Duration::days(732));
    let invalid_uris = [
        query_uri(TRENDS, &[("metric", "bogus")]),
        query_uri(TRENDS, &[("entity_type", "ASN")]),
        query_uri(TRENDS, &[("entity_key", &too_long)]),
        query_uri(TRENDS, &[("entity_key", "bad@key")]),
        query_uri(TRENDS, &[("entity_key", "bad\u{0007}key")]),
        query_uri(TRENDS, &[("from", "not-a-date")]),
        query_uri(TRENDS, &[("from", &to), ("to", &from)]),
        query_uri(TRENDS, &[("from", &range_731), ("to", &to)]),
        query_uri(TRENDS, &[("from", &range_731_from), ("to", &to)]),
        query_uri(TRENDS, &[("as_of", "2026-01-01")]),
    ];
    for uri in invalid_uris {
        expect_error(
            &app,
            &uri,
            &jar,
            IP_TRENDS,
            StatusCode::BAD_REQUEST,
            "bad_request",
            &uri,
        )
        .await;
    }
    // The exact 730-day boundary is accepted.
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_key", "PL"),
            ("from", &range_730),
            ("to", &to),
        ],
    );
    let boundary = get_json(&app, &uri, &jar, IP_TRENDS).await;
    assert_eq!(boundary["available"], true);

    let as_of = query_uri(TRENDS, &[("as_of", "2026-01-01")]);
    let body = expect_error(
        &app,
        &as_of,
        &jar,
        IP_TRENDS,
        StatusCode::BAD_REQUEST,
        "bad_request",
        "trends as_of",
    )
    .await;
    assert_eq!(body["error"]["message"], AS_OF_HISTORY_MESSAGE);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_watchlist_crud_validation_limits_and_ownership(pool: PgPool) {
    let (state, app, owner_jar, owner_id) = login_user(
        &pool,
        IP_OWNER,
        "network-watchlist-owner",
        "network watchlist owner password",
    )
    .await;
    let (other_jar, other_id) = login_existing_user(
        &state,
        &app,
        &pool,
        IP_OTHER,
        "network-watchlist-other",
        "network watchlist other password",
    )
    .await;

    let wd1 = insert_watchdog(&pool, owner_id, "Owner watchdog 1").await;
    let wd2 = insert_watchdog(&pool, owner_id, "Owner watchdog 2").await;
    let other_wd = insert_watchdog(&pool, other_id, "Other watchdog").await;

    let base = chrono::Utc::now() - Duration::hours(2);
    let row_a =
        insert_watchlist_row(&pool, owner_id, wd1, "CITY", "city-a", "ANY", true, base).await;
    let row_b = insert_watchlist_row(
        &pool,
        owner_id,
        wd2,
        "ROUTE",
        "route-1",
        "ROUTE_CHANGED",
        true,
        base + Duration::minutes(30),
    )
    .await;
    let _inactive = insert_watchlist_row(
        &pool,
        owner_id,
        wd1,
        "SOURCE",
        "stale-src",
        "FRESHNESS_STALE",
        false,
        base + Duration::minutes(10),
    )
    .await;
    let other_row = insert_watchlist_row(
        &pool, other_id, other_wd, "COUNTRY", "DE", "OUTAGE", true, base,
    )
    .await;

    let listed = get_json(&app, WATCHLIST, &owner_jar, IP_OWNER).await;
    assert_no_forbidden_history_payload(&listed);
    let items = listed.as_array().expect("watchlist array");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], row_a);
    assert_eq!(items[1]["id"], row_b);
    assert_keys(
        &items[0],
        &[
            "active",
            "change_filter",
            "created_at",
            "entity_key",
            "entity_type",
            "id",
            "updated_at",
            "watchdog_id",
        ],
    );
    assert_eq!(items[0]["active"], true);
    assert_eq!(items[0]["entity_type"], "CITY");
    assert_eq!(items[0]["entity_key"], "city-a");
    assert_eq!(items[0]["change_filter"], "ANY");
    assert_eq!(items[0]["watchdog_id"], wd1.to_string());

    let other_list = get_json(&app, WATCHLIST, &other_jar, IP_OTHER).await;
    assert_no_forbidden_history_payload(&other_list);
    let other_items = other_list.as_array().expect("other watchlist");
    assert_eq!(other_items.len(), 1);
    assert_eq!(other_items[0]["id"], other_row);
    assert_eq!(other_items[0]["entity_key"], "DE");
    assert_eq!(other_items[0]["watchdog_id"], other_wd.to_string());

    // Maybe also check owner response doesn't contain other's key/watchdog.
    let serialized = serde_json::to_string(&listed).expect("serialize watchlist");
    assert!(!serialized.contains(&other_wd.to_string()));
    assert!(!serialized.contains("\"DE\""));

    // Missing CSRF cannot create a row.
    let response = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        false,
        Some(watchlist_body(wd1)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "forbidden");

    let active_count = |pool: PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM network_watchlist WHERE user_id = $1 AND active",
        )
        .bind(owner_id)
        .fetch_one(&pool)
        .await
        .expect("count active watchlist")
    };
    assert_eq!(active_count(pool.clone()).await, 2);

    // Create succeeds and stores the authenticated owner.
    let response = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(watchlist_body(wd1)),
    )
    .await;
    let status = response.status();
    let created = common::body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_no_forbidden_history_payload(&created);
    assert_keys(
        &created,
        &[
            "active",
            "change_filter",
            "created_at",
            "entity_key",
            "entity_type",
            "id",
            "updated_at",
            "watchdog_id",
        ],
    );
    assert_eq!(created["active"], true);
    assert_eq!(created["entity_type"], "CITY");
    assert_eq!(created["entity_key"], "city-new");
    assert_eq!(created["change_filter"], "ANY");
    assert_eq!(created["watchdog_id"], wd1.to_string());
    let created_id = created["id"].as_i64().expect("created id");
    let stored: (Uuid, Uuid, bool, String) = sqlx::query_as(
        "SELECT user_id, watchdog_id, active, entity_key
         FROM network_watchlist WHERE id = $1",
    )
    .bind(created_id)
    .fetch_one(&pool)
    .await
    .expect("stored watchlist row");
    assert_eq!(stored.0, owner_id);
    assert_eq!(stored.1, wd1);
    assert!(stored.2);
    assert_eq!(stored.3, "city-new");
    assert_eq!(active_count(pool.clone()).await, 3);

    // Duplicate active tuple -> 409 conflict.
    let duplicate = expect_send_error(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(watchlist_body(wd1)),
        StatusCode::CONFLICT,
        "conflict",
        "duplicate watchlist",
    )
    .await;
    assert_eq!(duplicate["error"]["code"], "conflict");
    assert_eq!(active_count(pool.clone()).await, 3);

    // Validation failures, foreign/nonexistent watchdogs and unsafe keys.
    let too_long = "k".repeat(129);
    let missing_all = json!({});
    let mut missing_key = watchlist_body(wd1);
    missing_key
        .as_object_mut()
        .expect("object")
        .remove("entity_key");
    let mut missing_filter = watchlist_body(wd1);
    missing_filter
        .as_object_mut()
        .expect("object")
        .remove("change_filter");
    let mut missing_watchdog = watchlist_body(wd1);
    missing_watchdog
        .as_object_mut()
        .expect("object")
        .remove("watchdog_id");
    let invalid_cases: Vec<(Value, StatusCode, &str)> = vec![
        (missing_all.clone(), StatusCode::BAD_REQUEST, "empty body"),
        (missing_key, StatusCode::BAD_REQUEST, "missing entity_key"),
        (
            missing_filter,
            StatusCode::BAD_REQUEST,
            "missing change_filter",
        ),
        (
            missing_watchdog,
            StatusCode::BAD_REQUEST,
            "missing watchdog_id",
        ),
        (
            json!({
                "watchdog_id": "not-a-uuid",
                "entity_type": "CITY",
                "entity_key": "x",
                "change_filter": "ANY"
            }),
            StatusCode::BAD_REQUEST,
            "invalid watchdog uuid",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["watchdog_id"] = json!(Uuid::new_v4().to_string());
                body
            },
            StatusCode::NOT_FOUND,
            "nonexistent watchdog",
        ),
        (
            watchlist_body(other_wd),
            StatusCode::NOT_FOUND,
            "foreign watchdog",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["entity_type"] = json!("BOGUS");
                body
            },
            StatusCode::BAD_REQUEST,
            "invalid entity_type",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["change_filter"] = json!("BOGUS");
                body
            },
            StatusCode::BAD_REQUEST,
            "invalid change_filter",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["entity_key"] = json!("   ");
                body
            },
            StatusCode::BAD_REQUEST,
            "blank entity_key",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["entity_key"] = json!(too_long);
                body
            },
            StatusCode::BAD_REQUEST,
            "too long entity_key",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["entity_key"] = json!("bad@key");
                body
            },
            StatusCode::BAD_REQUEST,
            "at-sign entity_key",
        ),
        (
            {
                let mut body = watchlist_body(wd1);
                body["entity_key"] = json!("bad\u{0007}key");
                body
            },
            StatusCode::BAD_REQUEST,
            "control entity_key",
        ),
    ];
    for (payload, expected, context) in invalid_cases {
        let expected_code = if expected == StatusCode::NOT_FOUND {
            "not_found"
        } else {
            "bad_request"
        };
        expect_send_error(
            &app,
            Method::POST,
            WATCHLIST,
            &owner_jar,
            IP_OWNER,
            true,
            Some(payload),
            expected,
            expected_code,
            context,
        )
        .await;
    }
    assert_eq!(active_count(pool.clone()).await, 3);

    // Enum values trim/canonicalize; entity_key 128 chars accepted.
    let long_key = "k".repeat(128);
    let normalized = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(json!({
            "watchdog_id": wd1.to_string(),
            "entity_type": " ixp ",
            "entity_key": long_key,
            "change_filter": " route_changed "
        })),
    )
    .await;
    let status = normalized.status();
    let normalized = common::body_json(normalized).await;
    assert_eq!(status, StatusCode::CREATED, "{normalized}");
    assert_eq!(normalized["entity_type"], "IXP");
    assert_eq!(normalized["change_filter"], "ROUTE_CHANGED");
    assert_eq!(normalized["entity_key"], "k".repeat(128));
    assert_eq!(active_count(pool.clone()).await, 4);

    // Seed up to the 50-active-per-user limit.
    for index in 0..46 {
        insert_watchlist_row(
            &pool,
            owner_id,
            wd1,
            "CITY",
            &format!("bulk-{index:02}"),
            "ANY",
            true,
            base + Duration::minutes(1) + Duration::seconds(index),
        )
        .await;
    }
    assert_eq!(active_count(pool.clone()).await, 50);
    let over_limit = expect_send_error(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(json!({
            "watchdog_id": wd1.to_string(),
            "entity_type": "CITY",
            "entity_key": "over-limit",
            "change_filter": "ANY"
        })),
        StatusCode::CONFLICT,
        "conflict",
        "watchlist limit",
    )
    .await;
    assert_eq!(over_limit["error"]["code"], "conflict");
    assert_eq!(active_count(pool.clone()).await, 50);

    // DELETE requires CSRF, ownership and a positive id; foreign/missing ids
    // are indistinguishable 404s.
    let delete_uri = format!("{WATCHLIST}/{row_b}");
    let response = send_json(
        &app,
        Method::DELETE,
        &delete_uri,
        &owner_jar,
        IP_OWNER,
        false,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "forbidden");
    let still_active: bool =
        sqlx::query_scalar("SELECT active FROM network_watchlist WHERE id = $1")
            .bind(row_b)
            .fetch_one(&pool)
            .await
            .expect("row_b remains active");
    assert!(still_active);

    for (uri, expected_status, expected_code, context) in [
        (
            format!("{WATCHLIST}/{other_row}"),
            StatusCode::NOT_FOUND,
            "not_found",
            "foreign watchlist delete",
        ),
        (
            format!("{WATCHLIST}/999999999"),
            StatusCode::NOT_FOUND,
            "not_found",
            "missing watchlist delete",
        ),
        (
            format!("{WATCHLIST}/0"),
            StatusCode::BAD_REQUEST,
            "bad_request",
            "zero watchlist delete",
        ),
    ] {
        expect_send_error(
            &app,
            Method::DELETE,
            &uri,
            &owner_jar,
            IP_OWNER,
            true,
            None,
            expected_status,
            expected_code,
            context,
        )
        .await;
    }
    let response = send_json(
        &app,
        Method::DELETE,
        &format!("{WATCHLIST}/abc"),
        &owner_jar,
        IP_OWNER,
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let envelope = common::body_json(response).await;
    assert_eq!(envelope["error"]["code"], "bad_request");
    assert_eq!(envelope["error"]["message"], "path parameter is invalid");
    let other_still_active: bool =
        sqlx::query_scalar("SELECT active FROM network_watchlist WHERE id = $1")
            .bind(other_row)
            .fetch_one(&pool)
            .await
            .expect("other row still active");
    assert!(other_still_active);

    // Owner deletes an active row (soft-deactivate); repeated delete is 404.
    let response = send_json(
        &app,
        Method::DELETE,
        &delete_uri,
        &owner_jar,
        IP_OWNER,
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(common::body_bytes(response).await.is_empty());
    let active: bool = sqlx::query_scalar("SELECT active FROM network_watchlist WHERE id = $1")
        .bind(row_b)
        .fetch_one(&pool)
        .await
        .expect("row_b");
    assert!(!active);
    assert_eq!(active_count(pool.clone()).await, 49);
    let listed = get_json(&app, WATCHLIST, &owner_jar, IP_OWNER).await;
    let items = listed.as_array().expect("watchlist");
    assert_eq!(items.len(), 49);
    assert!(!items.iter().any(|item| item["id"] == row_b));

    let response = send_json(
        &app,
        Method::DELETE,
        &delete_uri,
        &owner_jar,
        IP_OWNER,
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");

    // Re-adding the same tuple reactivates the soft-deleted row and returns
    // to the 50-active limit.
    let reactivated = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(json!({
            "watchdog_id": wd2.to_string(),
            "entity_type": "ROUTE",
            "entity_key": "route-1",
            "change_filter": "ROUTE_CHANGED"
        })),
    )
    .await;
    let status = reactivated.status();
    let reactivated = common::body_json(reactivated).await;
    assert_eq!(status, StatusCode::CREATED, "{reactivated}");
    assert_eq!(reactivated["active"], true);
    assert_eq!(reactivated["id"], row_b);
    assert_eq!(active_count(pool.clone()).await, 50);
    assert_eq!(
        get_json(&app, WATCHLIST, &owner_jar, IP_OWNER)
            .await
            .as_array()
            .expect("watchlist")
            .len(),
        50
    );

    // A create/delete cycle changes only network_watchlist.
    let before: Vec<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT (SELECT count(*) FROM watchdogs)
              + (SELECT count(*) FROM alert_events)
              + (SELECT count(*) FROM network_change_events)
              + (SELECT count(*) FROM network_trend_points)
              + (SELECT count(*) FROM network_entity_snapshots)",
    )
    .fetch_one(&pool)
    .await
    .map(|row| vec![row.0])
    .expect("count related tables");
    let delete_created = format!("{WATCHLIST}/{created_id}");
    let response = send_json(
        &app,
        Method::DELETE,
        &delete_created,
        &owner_jar,
        IP_OWNER,
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let replacement = send_json(
        &app,
        Method::POST,
        WATCHLIST,
        &owner_jar,
        IP_OWNER,
        true,
        Some(json!({
            "watchdog_id": wd1.to_string(),
            "entity_type": "SOURCE",
            "entity_key": "freshness-src",
            "change_filter": "FRESHNESS_STALE"
        })),
    )
    .await;
    assert_eq!(replacement.status(), StatusCode::CREATED);
    let after: Vec<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT (SELECT count(*) FROM watchdogs)
              + (SELECT count(*) FROM alert_events)
              + (SELECT count(*) FROM network_change_events)
              + (SELECT count(*) FROM network_trend_points)
              + (SELECT count(*) FROM network_entity_snapshots)",
    )
    .fetch_one(&pool)
    .await
    .map(|row| vec![row.0])
    .expect("count related tables");
    assert_eq!(after, before, "watchlist CRUD must not write other tables");
    let alert_events: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events")
        .fetch_one(&pool)
        .await
        .expect("alert events count");
    assert_eq!(alert_events, 0);

    // Owner's list remains isolated from the other user's row.
    let owner_list = get_json(&app, WATCHLIST, &owner_jar, IP_OWNER).await;
    let serialized = serde_json::to_string(&owner_list).expect("serialize owner list");
    assert!(!serialized.contains(&other_wd.to_string()));
    assert!(!serialized.contains("\"DE\""));
    let other_list = get_json(&app, WATCHLIST, &other_jar, IP_OTHER).await;
    assert_eq!(other_list.as_array().expect("other list").len(), 1);
}
