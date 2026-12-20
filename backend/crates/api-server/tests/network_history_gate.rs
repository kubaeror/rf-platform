//! Wave 7 network history/trends source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_history_gate -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use common::network_history::{
    CHANGES, HISTORY_NOTICE, SRC_A, SRC_B, SRC_CONSENT, SRC_DISABLED, SRC_PENDING, TRENDS,
    approve_with_consent, assert_no_forbidden_history_payload, get_error, get_json, login_user,
    query_uri, seed_history, set_source_gate, suspend_consent_source,
};

const IP_GATE: &str = "198.51.100.161";

fn assert_contains_key(serialized: &str, value: &str) {
    assert!(
        !serialized.contains(value),
        "hidden value {value} leaked: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn changes_and_trends_respect_source_gates_consent_and_inactive_rows(pool: PgPool) {
    let (_state, app, jar, _user_id) = login_user(
        &pool,
        IP_GATE,
        "network-history-gate-user",
        "network history gate password",
    )
    .await;
    let fx = seed_history(&pool).await;
    let today = fx.today;

    // Baseline: A/B visible, hidden source rows absent.
    let base_changes = get_json(&app, CHANGES, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&base_changes);
    assert_eq!(base_changes["total"], 6);
    let base_serialized = serde_json::to_string(&base_changes).expect("serialize");
    for hidden in ["pending-city", "disabled-fac", "64500"] {
        assert_contains_key(&base_serialized, hidden);
    }

    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "PL"),
        ],
    );
    let base_pl = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&base_pl);
    assert_eq!(base_pl["available"], true);
    assert_eq!(base_pl["gated"], false);
    assert_eq!(base_pl["metrics"][0]["points"][2]["value"], 15.0);

    // Disabling source A hides its change events and trend points while
    // source B keeps the endpoint ungated.
    set_source_gate(&pool, SRC_A, false, "approved").await;
    let uri = query_uri(CHANGES, &[("entity_type", "ROUTE"), ("entity_key", "1001")]);
    let hidden_changes = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&hidden_changes);
    assert_eq!(hidden_changes["total"], 0);
    assert_eq!(hidden_changes["items"], json!([]));

    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "DE"),
        ],
    );
    let hidden_de = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&hidden_de);
    assert_eq!(hidden_de["available"], false);
    assert_eq!(hidden_de["gated"], false);
    assert_eq!(hidden_de["metrics"], json!([]));

    // PL still has source B's duplicate point (99.0), but source A's three
    // points (including 15.0) are hidden.
    let pl_uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "PL"),
        ],
    );
    let hidden_pl = get_json(&app, &pl_uri, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&hidden_pl);
    assert_eq!(hidden_pl["available"], true);
    assert_eq!(hidden_pl["gated"], false);
    let hidden_points = hidden_pl["metrics"][0]["points"]
        .as_array()
        .expect("points");
    assert_eq!(hidden_points.len(), 1);
    assert_eq!(hidden_points[0]["value"], 99.0);
    let serialized = serde_json::to_string(&hidden_pl).expect("serialize");
    assert_contains_key(&serialized, "15.0");

    // Pending status also gates the source even when enabled.
    set_source_gate(&pool, SRC_A, true, "pending").await;
    let pending_trends = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&pending_trends);
    assert_eq!(pending_trends["available"], false);
    assert_eq!(pending_trends["metrics"], json!([]));
    let pending_pl = get_json(&app, &pl_uri, &jar, IP_GATE).await;
    assert_eq!(pending_pl["available"], true);
    assert_eq!(pending_pl["metrics"][0]["points"][0]["value"], 99.0);
    let uri = query_uri(CHANGES, &[("entity_type", "ROUTE")]);
    let pending_changes = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_eq!(pending_changes["total"], 0);

    // Restoring source A brings both change events and trend points back.
    set_source_gate(&pool, SRC_A, true, "approved").await;
    let uri = query_uri(CHANGES, &[("entity_type", "ROUTE"), ("entity_key", "1001")]);
    let restored_changes = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_eq!(restored_changes["total"], 2);
    assert_eq!(restored_changes["items"][0]["id"], fx.change_route_updated);
    let uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "DE"),
        ],
    );
    let restored_de = get_json(&app, &uri, &jar, IP_GATE).await;
    assert_eq!(restored_de["available"], true);
    assert_eq!(restored_de["metrics"][0]["points"][0]["value"], 7.0);
    let restored_pl = get_json(&app, &pl_uri, &jar, IP_GATE).await;
    assert_eq!(restored_pl["available"], true);
    assert_eq!(
        restored_pl["metrics"][0]["points"]
            .as_array()
            .expect("points")
            .len(),
        3
    );
    assert_eq!(restored_pl["metrics"][0]["points"][2]["value"], 15.0);

    // Consent-required source stays hidden while pending; approving it with
    // written-consent evidence exposes it, and suspending it hides it again.
    let consent_change_uri = query_uri(CHANGES, &[("entity_type", "ASN"), ("entity_key", "64500")]);
    let consent_trend_uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "consent-pt"),
        ],
    );
    let hidden_consent_change = get_json(&app, &consent_change_uri, &jar, IP_GATE).await;
    assert_eq!(hidden_consent_change["total"], 0);
    let hidden_consent_trend = get_json(&app, &consent_trend_uri, &jar, IP_GATE).await;
    assert_eq!(hidden_consent_trend["available"], false);
    assert_eq!(hidden_consent_trend["metrics"], json!([]));

    approve_with_consent(&pool, SRC_CONSENT, "Synthetic written consent", today).await;
    let visible_consent_change = get_json(&app, &consent_change_uri, &jar, IP_GATE).await;
    assert_eq!(visible_consent_change["total"], 1);
    assert_eq!(visible_consent_change["items"][0]["id"], fx.change_consent);
    let visible_consent_trend = get_json(&app, &consent_trend_uri, &jar, IP_GATE).await;
    assert_eq!(visible_consent_trend["available"], true);
    assert_eq!(visible_consent_trend["gated"], false);
    assert_eq!(
        visible_consent_trend["metrics"][0]["points"][0]["value"],
        7.0
    );

    suspend_consent_source(&pool, SRC_CONSENT).await;
    let hidden_again_change = get_json(&app, &consent_change_uri, &jar, IP_GATE).await;
    assert_eq!(hidden_again_change["total"], 0);
    let hidden_again_trend = get_json(&app, &consent_trend_uri, &jar, IP_GATE).await;
    assert_eq!(hidden_again_trend["available"], false);

    // Pending/disabled sources remain hidden regardless of A/B state.
    for (source_key, entity_key) in [(SRC_PENDING, "pending-fr"), (SRC_DISABLED, "disabled-es")] {
        let uri = query_uri(
            TRENDS,
            &[
                ("metric", "routes_active"),
                ("entity_type", "COUNTRY"),
                ("entity_key", entity_key),
            ],
        );
        let hidden = get_json(&app, &uri, &jar, IP_GATE).await;
        assert_eq!(hidden["available"], false, "{source_key}");
        assert_eq!(hidden["metrics"], json!([]), "{source_key}");
    }

    // Inactive trend rows stay hidden even when their approved source is on.
    let inactive_uri = query_uri(
        TRENDS,
        &[
            ("metric", "routes_active"),
            ("entity_type", "COUNTRY"),
            ("entity_key", "inactive-it"),
        ],
    );
    let inactive = get_json(&app, &inactive_uri, &jar, IP_GATE).await;
    assert_eq!(inactive["available"], false);
    assert_eq!(inactive["metrics"], json!([]));

    // With all approved+enabled sources disabled, both endpoints are fully
    // gated and return empty data with the history notice.
    set_source_gate(&pool, SRC_A, false, "approved").await;
    set_source_gate(&pool, SRC_B, false, "approved").await;

    let gated_changes = get_json(&app, CHANGES, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&gated_changes);
    assert_eq!(gated_changes["total"], 0);
    assert_eq!(gated_changes["items"], json!([]));

    let gated_trends = get_json(&app, TRENDS, &jar, IP_GATE).await;
    assert_no_forbidden_history_payload(&gated_trends);
    assert_eq!(gated_trends["available"], false);
    assert_eq!(gated_trends["gated"], true);
    assert_eq!(gated_trends["metrics"], json!([]));
    assert!(
        gated_trends["notices"]
            .as_array()
            .expect("notices")
            .iter()
            .any(|notice| notice == HISTORY_NOTICE),
        "history notice missing when gated: {gated_trends}"
    );

    // Restore both approved sources; all data returns and flags flip back.
    set_source_gate(&pool, SRC_A, true, "approved").await;
    set_source_gate(&pool, SRC_B, true, "approved").await;
    let restored = get_json(&app, CHANGES, &jar, IP_GATE).await;
    assert_eq!(restored["total"], 6);
    let restored_trends = get_json(&app, TRENDS, &jar, IP_GATE).await;
    assert_eq!(restored_trends["available"], true);
    assert_eq!(restored_trends["gated"], false);

    // Unauthorized calls remain 401 even when the data is gated.
    set_source_gate(&pool, SRC_A, false, "approved").await;
    let anonymous = common::CookieJar::default();
    for uri in [CHANGES, TRENDS] {
        let (status, body) = get_error(&app, uri, &anonymous, IP_GATE).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }
}
