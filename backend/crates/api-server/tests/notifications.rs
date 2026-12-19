//! Notification center API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test notifications -- --ignored`
//!
//! Every route is mounted under the protected router, so it requires a
//! session and POST mutations require CSRF. Rows are owner-scoped: another
//! user's notification id is a 404. Notification responses never include the
//! internal payload, dedupe key, delivery attempts, or watchdog endpoint.

mod common;

use std::path::Path;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use uuid::Uuid;

use api_server::app;
use api_server::models::Role;

use common::{CookieJar, body_json, body_text, login_ok, request, seed_user, send, state};

const NOTIFICATIONS: &str = "/api/v1/notifications";
const UNREAD_COUNT: &str = "/api/v1/notifications/unread-count";
const READ_ALL: &str = "/api/v1/notifications/read-all";

const IP_AUTH: &str = "203.0.113.250";
const IP_CSRF: &str = "203.0.113.251";
const IP_LIST: &str = "203.0.113.252";
const IP_ACTIONS: &str = "203.0.113.253";

const ENDPOINT_SECRET: &str =
    "https://discord.com/api/webhooks/999999999999999999/notification-endpoint-secret";

type ReadDismissState = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);
type ThreeReadDismissStates = (
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);
const PAYLOAD_SECRET: &str = "NOTIFICATION_PAYLOAD_SECRET";

async fn login_as_user(
    pool: &PgPool,
    state: &api_server::AppState,
    app: &Router,
    ip: &str,
    username: &str,
    password: &str,
) -> (CookieJar, Uuid) {
    let id = seed_user(pool, username, password, Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(state, app, &mut jar, ip, username, password).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "user login failed: {}",
        body_text(response).await
    );
    (jar, id)
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    with_csrf: bool,
    body: Option<Value>,
) -> Response {
    send(app, request(method, uri, ip, jar, with_csrf, body)).await
}

async fn expect_json(response: Response, expected: StatusCode, context: &str) -> Value {
    let status = response.status();
    let headers = response.headers().clone();
    let body = body_json(response).await;
    assert_eq!(status, expected, "{context}: body={body}");
    if expected != StatusCode::UNAUTHORIZED && expected != StatusCode::FORBIDDEN {
        assert_eq!(
            headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json"),
            "{context}: content type"
        );
        assert_eq!(
            headers
                .get(CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{context}: JSON must be no-store"
        );
    }
    body
}

fn sorted_keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn items(body: &Value) -> &[Value] {
    body["items"].as_array().expect("items array")
}

fn notification_keys() -> Vec<&'static str> {
    vec![
        "body",
        "created_at",
        "dismissed_at",
        "entity_id",
        "entity_type",
        "event_type",
        "id",
        "read_at",
        "status",
        "title",
        "watchdog_id",
        "watchdog_name",
    ]
}

async fn seed_watchdog(pool: &PgPool, user_id: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO watchdogs
             (user_id, name, channel_type, target_endpoint, center_point, radius_meters,
              event_types, is_active)
         VALUES ($1, $2, 'DISCORD_WEBHOOK', $3,
                 ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
                 50000, ARRAY['STATION_NEW'], true)
         RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(ENDPOINT_SECRET)
    .fetch_one(pool)
    .await
    .expect("insert watchdog")
}

struct SeedAlert<'a> {
    id: Option<Uuid>,
    event_type: &'a str,
    title: &'a str,
    body: &'a str,
    created_at: &'a str,
    read_at: Option<&'a str>,
    dismissed_at: Option<&'a str>,
}

async fn seed_alert(pool: &PgPool, watchdog_id: Uuid, user_id: Uuid, alert: SeedAlert<'_>) -> Uuid {
    let id = alert.id.unwrap_or_else(Uuid::new_v4);
    let dedupe_key = format!("{:0>64}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO alert_events
             (id, watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
              payload, dedupe_key, status, attempts, next_attempt_at, sent_at, error,
              created_at, read_at, dismissed_at)
         VALUES ($1, $2, $3, $4, 'STATION', 'station-1', $5, $6,
                 $7::jsonb, $8, 'SENT', 1, now(), $9::timestamptz, NULL,
                 $10::timestamptz, $11::timestamptz, $12::timestamptz)",
    )
    .bind(id)
    .bind(watchdog_id)
    .bind(user_id)
    .bind(alert.event_type)
    .bind(alert.title)
    .bind(alert.body)
    .bind(format!(r#"{{"secret":"{PAYLOAD_SECRET}"}}"#))
    .bind(dedupe_key)
    .bind(alert.created_at)
    .bind(alert.created_at)
    .bind(alert.read_at)
    .bind(alert.dismissed_at)
    .execute(pool)
    .await
    .expect("insert alert event");
    id
}

fn assert_no_private_fields(body: &Value) {
    let raw = body.to_string();
    for forbidden in [
        "target_endpoint",
        "payload",
        "dedupe_key",
        "next_attempt_at",
        "attempts",
        "user_id",
        ENDPOINT_SECRET,
        PAYLOAD_SECRET,
    ] {
        assert!(
            !raw.contains(forbidden),
            "notification response must not expose {forbidden}: {raw}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn notification_routes_require_auth_and_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let id = Uuid::new_v4();
    let anonymous = CookieJar::default();

    for (method, uri) in [
        (Method::GET, NOTIFICATIONS.to_string()),
        (Method::GET, UNREAD_COUNT.to_string()),
        (Method::POST, format!("{NOTIFICATIONS}/{id}/read")),
        (Method::POST, format!("{NOTIFICATIONS}/{id}/dismiss")),
        (Method::POST, READ_ALL.to_string()),
    ] {
        let response =
            send_json(&app, method.clone(), &uri, &anonymous, IP_AUTH, false, None).await;
        let body = expect_json(response, StatusCode::UNAUTHORIZED, &uri).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CSRF,
        "notifications-csrf",
        "notifications csrf password",
    )
    .await;

    for (method, uri) in [
        (Method::POST, format!("{NOTIFICATIONS}/{id}/read")),
        (Method::POST, format!("{NOTIFICATIONS}/{id}/dismiss")),
        (Method::POST, READ_ALL.to_string()),
    ] {
        let response = send_json(&app, method, &uri, &jar, IP_CSRF, false, None).await;
        let body = expect_json(response, StatusCode::FORBIDDEN, &uri).await;
        assert_eq!(body["error"]["code"], "forbidden", "{uri}");
    }

    let list = expect_json(
        send_json(&app, Method::GET, NOTIFICATIONS, &jar, IP_CSRF, false, None).await,
        StatusCode::OK,
        NOTIFICATIONS,
    )
    .await;
    assert_eq!(list["total"], 0);
    let count = expect_json(
        send_json(&app, Method::GET, UNREAD_COUNT, &jar, IP_CSRF, false, None).await,
        StatusCode::OK,
        UNREAD_COUNT,
    )
    .await;
    assert_eq!(count["unread"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn notification_list_filters_order_pagination_and_projection(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "notification-list",
        "notification list password",
    )
    .await;

    let watchdog_id = seed_watchdog(&state.db, user_id, "Watchdog Warszawa").await;

    let unread_old = seed_alert(
        &state.db,
        watchdog_id,
        user_id,
        SeedAlert {
            id: None,
            event_type: "STATION_CHANGED",
            title: "Stary unread",
            body: "Treść starego",
            created_at: "2026-12-10T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let tie_low = seed_alert(
        &state.db,
        watchdog_id,
        user_id,
        SeedAlert {
            id: Some(Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap()),
            event_type: "STATION_NEW",
            title: "Remis low",
            body: "Treść remisu low",
            created_at: "2026-12-12T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let tie_high = seed_alert(
        &state.db,
        watchdog_id,
        user_id,
        SeedAlert {
            id: Some(Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap()),
            event_type: "BTS_NEW",
            title: "Remis high",
            body: "Treść remisu high",
            created_at: "2026-12-12T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let read = seed_alert(
        &state.db,
        watchdog_id,
        user_id,
        SeedAlert {
            id: None,
            event_type: "TEST",
            title: "Przeczytany",
            body: "Treść przeczytanego",
            created_at: "2026-12-11T10:00:00Z",
            read_at: Some("2026-12-11T11:00:00Z"),
            dismissed_at: None,
        },
    )
    .await;
    let dismissed = seed_alert(
        &state.db,
        watchdog_id,
        user_id,
        SeedAlert {
            id: None,
            event_type: "REPEATER_NEW",
            title: "Ukryty",
            body: "Treść ukrytego",
            created_at: "2026-12-13T10:00:00Z",
            read_at: Some("2026-12-13T11:00:00Z"),
            dismissed_at: Some("2026-12-13T12:00:00Z"),
        },
    )
    .await;

    // Default status is unread; order is created_at DESC, id DESC.
    let default_list = expect_json(
        send_json(&app, Method::GET, NOTIFICATIONS, &jar, IP_LIST, false, None).await,
        StatusCode::OK,
        "default unread list",
    )
    .await;
    assert_eq!(default_list["total"], 3);
    assert_eq!(default_list["limit"], 50);
    assert_eq!(default_list["offset"], 0);
    let rows = items(&default_list);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["id"], tie_high.to_string());
    assert_eq!(rows[1]["id"], tie_low.to_string());
    assert_eq!(rows[2]["id"], unread_old.to_string());
    assert_no_private_fields(&default_list);

    let first = &rows[0];
    assert_eq!(
        sorted_keys(first),
        notification_keys(),
        "NotificationSummary must expose exactly the documented fields"
    );
    assert_eq!(first["watchdog_id"], watchdog_id.to_string());
    assert_eq!(first["watchdog_name"], "Watchdog Warszawa");
    assert_eq!(first["event_type"], "BTS_NEW");
    assert_eq!(first["entity_type"], "STATION");
    assert_eq!(first["entity_id"], "station-1");
    assert_eq!(first["title"], "Remis high");
    assert_eq!(first["body"], "Treść remisu high");
    assert_eq!(first["status"], "UNREAD");
    assert!(first["read_at"].is_null());
    assert!(first["dismissed_at"].is_null());
    assert_eq!(first["created_at"], "2026-12-12T10:00:00Z");

    let all = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=all"),
            &jar,
            IP_LIST,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "all list",
    )
    .await;
    assert_eq!(all["total"], 4);
    let all_ids: Vec<String> = items(&all)
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(
        all_ids,
        vec![
            tie_high.to_string(),
            tie_low.to_string(),
            read.to_string(),
            unread_old.to_string(),
        ],
        "all excludes dismissed rows and sorts newest first"
    );
    assert!(!all_ids.contains(&dismissed.to_string()));
    assert_eq!(items(&all)[2]["status"], "READ");
    assert_eq!(items(&all)[2]["read_at"], "2026-12-11T11:00:00Z");

    let dismissed_list = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=dismissed"),
            &jar,
            IP_LIST,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "dismissed list",
    )
    .await;
    assert_eq!(dismissed_list["total"], 1);
    assert_eq!(items(&dismissed_list)[0]["id"], dismissed.to_string());
    assert_eq!(items(&dismissed_list)[0]["status"], "DISMISSED");
    assert_eq!(
        items(&dismissed_list)[0]["dismissed_at"],
        "2026-12-13T12:00:00Z"
    );

    let paged = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=unread&limit=1&offset=1"),
            &jar,
            IP_LIST,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "paged unread",
    )
    .await;
    assert_eq!(paged["total"], 3);
    assert_eq!(paged["limit"], 1);
    assert_eq!(paged["offset"], 1);
    assert_eq!(items(&paged).len(), 1);
    assert_eq!(items(&paged)[0]["id"], tie_low.to_string());

    let clamped = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?limit=500"),
            &jar,
            IP_LIST,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "limit clamped",
    )
    .await;
    assert_eq!(clamped["limit"], 200);
    let min_limit = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?limit=0"),
            &jar,
            IP_LIST,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "limit min clamped",
    )
    .await;
    assert_eq!(min_limit["limit"], 1);

    for invalid in ["read", "UNREAD", "unknown", "all,unread"] {
        let uri = format!("{NOTIFICATIONS}?status={invalid}");
        let response = send_json(&app, Method::GET, &uri, &jar, IP_LIST, false, None).await;
        let body = expect_json(response, StatusCode::BAD_REQUEST, invalid).await;
        assert_eq!(body["error"]["code"], "invalid_notification_status");
    }

    let count = expect_json(
        send_json(&app, Method::GET, UNREAD_COUNT, &jar, IP_LIST, false, None).await,
        StatusCode::OK,
        "unread count",
    )
    .await;
    assert_eq!(sorted_keys(&count), ["unread"]);
    assert_eq!(count["unread"], 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn notification_actions_are_idempotent_owner_scoped_and_isolated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar_a, user_a) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ACTIONS,
        "notification-owner",
        "notification owner password",
    )
    .await;
    let (jar_b, user_b) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ACTIONS,
        "notification-other",
        "notification other password",
    )
    .await;

    let watchdog_a = seed_watchdog(&state.db, user_a, "Watchdog A").await;
    let watchdog_b = seed_watchdog(&state.db, user_b, "Watchdog B").await;
    let n1 = seed_alert(
        &state.db,
        watchdog_a,
        user_a,
        SeedAlert {
            id: None,
            event_type: "STATION_NEW",
            title: "A1",
            body: "Treść A1",
            created_at: "2026-12-10T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let n2 = seed_alert(
        &state.db,
        watchdog_a,
        user_a,
        SeedAlert {
            id: None,
            event_type: "BTS_NEW",
            title: "A2",
            body: "Treść A2",
            created_at: "2026-12-11T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let n3 = seed_alert(
        &state.db,
        watchdog_a,
        user_a,
        SeedAlert {
            id: None,
            event_type: "STATION_CHANGED",
            title: "A3",
            body: "Treść A3",
            created_at: "2026-12-12T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;
    let foreign = seed_alert(
        &state.db,
        watchdog_b,
        user_b,
        SeedAlert {
            id: None,
            event_type: "TEST",
            title: "B1",
            body: "Treść B1",
            created_at: "2026-12-12T10:00:00Z",
            read_at: None,
            dismissed_at: None,
        },
    )
    .await;

    // Foreign ids are 404 for both read and dismiss and never touch the row.
    for action in ["read", "dismiss"] {
        let uri = format!("{NOTIFICATIONS}/{foreign}/{action}");
        let response = send_json(&app, Method::POST, &uri, &jar_a, IP_ACTIONS, true, None).await;
        let err = expect_json(response, StatusCode::NOT_FOUND, "foreign action").await;
        assert_eq!(err["error"]["code"], "notification_not_found");
    }
    let foreign_state: ReadDismissState =
        sqlx::query_as("SELECT read_at, dismissed_at FROM alert_events WHERE id = $1")
            .bind(foreign)
            .fetch_one(&state.db)
            .await
            .expect("foreign row");
    assert_eq!(foreign_state, (None, None), "foreign action mutated row");

    let count_a = expect_json(
        send_json(
            &app,
            Method::GET,
            UNREAD_COUNT,
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A count",
    )
    .await;
    assert_eq!(count_a["unread"], 3);
    let count_b = expect_json(
        send_json(
            &app,
            Method::GET,
            UNREAD_COUNT,
            &jar_b,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "B count",
    )
    .await;
    assert_eq!(count_b["unread"], 1);

    // Read n1 and repeat: idempotent and keeps the first read_at.
    let read_uri = format!("{NOTIFICATIONS}/{n1}/read");
    let read_first = expect_json(
        send_json(
            &app,
            Method::POST,
            &read_uri,
            &jar_a,
            IP_ACTIONS,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "read n1",
    )
    .await;
    assert_eq!(read_first["id"], n1.to_string());
    assert_eq!(read_first["status"], "READ");
    assert!(!read_first["read_at"].is_null());
    assert!(read_first["dismissed_at"].is_null());
    let read_at_first = read_first["read_at"].as_str().expect("read_at").to_string();

    let read_again = expect_json(
        send_json(
            &app,
            Method::POST,
            &read_uri,
            &jar_a,
            IP_ACTIONS,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "read n1 again",
    )
    .await;
    assert_eq!(read_again["status"], "READ");
    assert_eq!(read_again["read_at"], read_at_first);

    // Dismiss n2 (unread): sets both read_at and dismissed_at; repeat keeps both.
    let dismiss_uri = format!("{NOTIFICATIONS}/{n2}/dismiss");
    let dismiss_first = expect_json(
        send_json(
            &app,
            Method::POST,
            &dismiss_uri,
            &jar_a,
            IP_ACTIONS,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "dismiss n2",
    )
    .await;
    assert_eq!(dismiss_first["status"], "DISMISSED");
    assert!(!dismiss_first["read_at"].is_null());
    assert!(!dismiss_first["dismissed_at"].is_null());
    let read_at_dismiss = dismiss_first["read_at"]
        .as_str()
        .expect("read_at")
        .to_string();
    let dismissed_at_first = dismiss_first["dismissed_at"]
        .as_str()
        .expect("dismissed_at")
        .to_string();

    let dismiss_again = expect_json(
        send_json(
            &app,
            Method::POST,
            &dismiss_uri,
            &jar_a,
            IP_ACTIONS,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "dismiss n2 again",
    )
    .await;
    assert_eq!(dismiss_again["read_at"], read_at_dismiss);
    assert_eq!(dismiss_again["dismissed_at"], dismissed_at_first);

    let count_a = expect_json(
        send_json(
            &app,
            Method::GET,
            UNREAD_COUNT,
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A count after read and dismiss",
    )
    .await;
    assert_eq!(count_a["unread"], 1);

    let unread = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=unread"),
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A unread after actions",
    )
    .await;
    assert_eq!(unread["total"], 1);
    assert_eq!(items(&unread)[0]["id"], n3.to_string());

    let all = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=all"),
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A all after actions",
    )
    .await;
    let all_ids: Vec<String> = items(&all)
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(all_ids.len(), 2);
    assert!(all_ids.contains(&n1.to_string()));
    assert!(all_ids.contains(&n3.to_string()));
    assert!(!all_ids.contains(&n2.to_string()));

    let dismissed = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{NOTIFICATIONS}?status=dismissed"),
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A dismissed after actions",
    )
    .await;
    assert_eq!(dismissed["total"], 1);
    assert_eq!(items(&dismissed)[0]["id"], n2.to_string());

    // Read-all marks only own unread, non-dismissed rows (n3) and is idempotent.
    let first_all = expect_json(
        send_json(&app, Method::POST, READ_ALL, &jar_a, IP_ACTIONS, true, None).await,
        StatusCode::OK,
        "read-all",
    )
    .await;
    assert_eq!(sorted_keys(&first_all), ["updated"]);
    assert_eq!(first_all["updated"], 1);

    let second_all = expect_json(
        send_json(&app, Method::POST, READ_ALL, &jar_a, IP_ACTIONS, true, None).await,
        StatusCode::OK,
        "read-all again",
    )
    .await;
    assert_eq!(second_all["updated"], 0);

    let count_a = expect_json(
        send_json(
            &app,
            Method::GET,
            UNREAD_COUNT,
            &jar_a,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "A count after read-all",
    )
    .await;
    assert_eq!(count_a["unread"], 0);

    // n1 kept its original read_at; n2 remained dismissed; n3 became read.
    let (n1_read, n2_dismissed, n3_read): ThreeReadDismissStates = sqlx::query_as(
        "SELECT \
             (SELECT read_at FROM alert_events WHERE id = $1), \
             (SELECT dismissed_at FROM alert_events WHERE id = $2), \
             (SELECT read_at FROM alert_events WHERE id = $3)",
    )
    .bind(n1)
    .bind(n2)
    .bind(n3)
    .fetch_one(&state.db)
    .await
    .expect("post read-all states");
    assert_eq!(
        n1_read
            .expect("n1 read_at")
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
        DateTime::parse_from_rfc3339(&read_at_first)
            .expect("read timestamp")
            .with_timezone(&Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
    );
    assert_eq!(
        n2_dismissed
            .expect("n2 dismissed_at")
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
        DateTime::parse_from_rfc3339(&dismissed_at_first)
            .expect("dismiss timestamp")
            .with_timezone(&Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
    );
    assert!(n3_read.is_some());

    // User B was never affected by A's read-all or actions.
    let count_b = expect_json(
        send_json(
            &app,
            Method::GET,
            UNREAD_COUNT,
            &jar_b,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "B count after A read-all",
    )
    .await;
    assert_eq!(count_b["unread"], 1);
    let list_b = expect_json(
        send_json(
            &app,
            Method::GET,
            NOTIFICATIONS,
            &jar_b,
            IP_ACTIONS,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "B list",
    )
    .await;
    assert_eq!(list_b["total"], 1);
    assert_eq!(items(&list_b)[0]["id"], foreign.to_string());
    assert_eq!(items(&list_b)[0]["status"], "UNREAD");
}

#[sqlx::test(migrations = false)]
#[ignore]
async fn notification_migration_backfills_existing_rows_as_read(pool: PgPool) {
    let migrations_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let migrator = Migrator::new(migrations_path)
        .await
        .expect("load migrations from disk");

    migrator
        .run_to(53, &pool)
        .await
        .expect("apply migrations through 0053");

    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('backfill-user', 'not-a-real-hash', 'user') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert user");
    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs
             (user_id, name, channel_type, target_endpoint, center_point,
              radius_meters, event_types, is_active)
         VALUES ($1, 'Backfill watchdog', 'DISCORD_WEBHOOK',
                 'https://discord.com/api/webhooks/1/backfill',
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 50000, ARRAY['STATION_NEW'], true)
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    // Pre-0054 alert_events has no read_at/dismissed_at columns.
    let sent_id: Uuid = sqlx::query_scalar(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
              dedupe_key, status, sent_at, created_at)
         VALUES ($1, $2, 'STATION_NEW', 'STATION', 'station-1', 'Sent alert',
                 'Treść', $3, 'SENT', $4::timestamptz, $5::timestamptz)
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(format!("{:0>64}", "a".repeat(64)))
    .bind("2026-12-01T10:00:00Z")
    .bind("2026-12-01T09:00:00Z")
    .fetch_one(&pool)
    .await
    .expect("insert sent legacy alert");

    let unsent_id: Uuid = sqlx::query_scalar(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
              dedupe_key, status, sent_at, created_at)
         VALUES ($1, $2, 'STATION_CHANGED', 'STATION', 'station-1', 'Pending alert',
                 'Treść', $3, 'PENDING', NULL, $4::timestamptz)
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(format!("{:0>64}", "b".repeat(64)))
    .bind("2026-12-02T09:00:00Z")
    .fetch_one(&pool)
    .await
    .expect("insert pending legacy alert");

    migrator
        .run(&pool)
        .await
        .expect("apply migration 0054 and later migrations");

    let applied: Option<i64> = sqlx::query_scalar(
        "SELECT max(version) FROM _sqlx_migrations WHERE success AND version = 54",
    )
    .fetch_one(&pool)
    .await
    .expect("migration 54 applied");
    assert_eq!(applied, Some(54));

    let sent: ReadDismissState =
        sqlx::query_as("SELECT read_at, dismissed_at FROM alert_events WHERE id = $1")
            .bind(sent_id)
            .fetch_one(&pool)
            .await
            .expect("sent row");
    assert_eq!(
        sent.0.expect("sent read_at"),
        DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .expect("timestamp")
            .with_timezone(&Utc),
        "backfill must use sent_at when present"
    );
    assert!(sent.1.is_none());

    let unsent: ReadDismissState =
        sqlx::query_as("SELECT read_at, dismissed_at FROM alert_events WHERE id = $1")
            .bind(unsent_id)
            .fetch_one(&pool)
            .await
            .expect("pending row");
    assert_eq!(
        unsent.0.expect("unsent read_at"),
        DateTime::parse_from_rfc3339("2026-12-02T09:00:00Z")
            .expect("timestamp")
            .with_timezone(&Utc),
        "backfill must fall back to created_at when sent_at is NULL"
    );
    assert!(unsent.1.is_none());

    // New rows after 0054 start unread (both timestamps NULL).
    let new_id: Uuid = sqlx::query_scalar(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
              dedupe_key, status)
         VALUES ($1, $2, 'STATION_NEW', 'STATION', 'station-2', 'New alert',
                 'Treść', $3, 'PENDING')
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(format!("{:0>64}", "c".repeat(64)))
    .fetch_one(&pool)
    .await
    .expect("insert new alert");
    let new_state: ReadDismissState =
        sqlx::query_as("SELECT read_at, dismissed_at FROM alert_events WHERE id = $1")
            .bind(new_id)
            .fetch_one(&pool)
            .await
            .expect("new row");
    assert_eq!(new_state, (None, None));

    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_events
         WHERE user_id = $1 AND read_at IS NULL AND dismissed_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("unread count");
    assert_eq!(unread, 1, "only the post-migration alert starts unread");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn notification_center_grants_are_column_level_and_least_privilege(pool: PgPool) {
    for role in [
        "rf_api",
        "rf_watchdog",
        "rf_backup",
        "rf_ingestor",
        "rf_live",
        "rf_maint",
        "rf_bts_matcher",
    ] {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
                .bind(role)
                .fetch_one(&pool)
                .await
                .expect("check role");
        assert!(exists, "test role {role} must exist");
    }

    let readable: (bool, bool, bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT \
             has_table_privilege('rf_api', 'public.alert_events', 'SELECT'), \
             has_table_privilege('rf_api', 'public.alert_events', 'INSERT'), \
             has_table_privilege('rf_api', 'public.alert_events', 'UPDATE'), \
             has_table_privilege('rf_api', 'public.alert_events', 'DELETE'), \
             has_table_privilege('rf_api', 'public.alert_events', 'TRUNCATE'), \
             has_column_privilege('rf_api', 'public.alert_events', 'read_at', 'UPDATE'), \
             has_column_privilege('rf_api', 'public.alert_events', 'dismissed_at', 'UPDATE')",
    )
    .fetch_one(&pool)
    .await
    .expect("api alert_events privileges");
    assert_eq!(
        readable,
        (true, false, false, false, false, true, true),
        "rf_api may SELECT alert_events and UPDATE only read_at/dismissed_at"
    );

    let updateable_columns: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(array_agg(attname::text ORDER BY attname), ARRAY[]::text[]) \
         FROM pg_attribute \
         WHERE attrelid = to_regclass('public.alert_events') \
           AND attnum > 0 AND NOT attisdropped \
           AND has_column_privilege('rf_api', 'public.alert_events', attname, 'UPDATE') \
           AND NOT (attname = ANY (ARRAY['read_at', 'dismissed_at']))",
    )
    .fetch_one(&pool)
    .await
    .expect("other column update privileges");
    assert!(
        updateable_columns.is_empty(),
        "rf_api must not UPDATE other alert_events columns: {updateable_columns:?}"
    );

    // rf_watchdog table grants are converged by bootstrap/check-db-roles;
    // fresh migration-only test databases do not run bootstrap, so this test
    // asserts only the migration-owned API/backup grants below.

    let backup_alert_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege('rf_backup', 'public.alert_events', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("backup alert select");
    assert!(backup_alert_select);

    for role in ["rf_ingestor", "rf_live", "rf_maint", "rf_bts_matcher"] {
        let denied: bool = sqlx::query_scalar(
            "SELECT NOT has_table_privilege($1, 'public.alert_events', 'SELECT') \
                AND NOT has_table_privilege($1, 'public.alert_events', 'INSERT') \
                AND NOT has_table_privilege($1, 'public.alert_events', 'UPDATE') \
                AND NOT has_table_privilege($1, 'public.alert_events', 'DELETE')",
        )
        .bind(role)
        .fetch_one(&pool)
        .await
        .expect("alert events denial");
        assert!(denied, "{role} must be denied on alert_events");
    }

    let prefs_api: (bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT \
             has_table_privilege('rf_api', 'public.user_preferences', 'SELECT'), \
             has_table_privilege('rf_api', 'public.user_preferences', 'INSERT'), \
             has_table_privilege('rf_api', 'public.user_preferences', 'UPDATE'), \
             has_table_privilege('rf_api', 'public.user_preferences', 'DELETE'), \
             has_table_privilege('rf_api', 'public.user_preferences', 'TRUNCATE')",
    )
    .fetch_one(&pool)
    .await
    .expect("api preferences privileges");
    assert_eq!(prefs_api, (true, true, true, true, false));

    let prefs_backup: bool = sqlx::query_scalar(
        "SELECT has_table_privilege('rf_backup', 'public.user_preferences', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("backup preferences select");
    assert!(prefs_backup);

    for role in [
        "rf_watchdog",
        "rf_ingestor",
        "rf_live",
        "rf_maint",
        "rf_bts_matcher",
    ] {
        let denied: bool = sqlx::query_scalar(
            "SELECT NOT has_table_privilege($1, 'public.user_preferences', 'SELECT') \
                AND NOT has_table_privilege($1, 'public.user_preferences', 'INSERT') \
                AND NOT has_table_privilege($1, 'public.user_preferences', 'UPDATE') \
                AND NOT has_table_privilege($1, 'public.user_preferences', 'DELETE')",
        )
        .bind(role)
        .fetch_one(&pool)
        .await
        .expect("preferences denial");
        assert!(denied, "{role} must be denied on user_preferences");
    }

    for relation in ["alert_events", "user_preferences"] {
        let public_acl: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT 1 FROM pg_class c, \
                      aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl \
                 WHERE c.oid = to_regclass($1) AND acl.grantee = 0 \
             )",
        )
        .bind(format!("public.{relation}"))
        .fetch_one(&pool)
        .await
        .expect("public acl");
        assert!(!public_acl, "PUBLIC must have no privileges on {relation}");
    }

    // 0059: the rf_api test-alert path uses the SECURITY DEFINER queue helper
    // instead of table-level INSERT on alert_events. Only rf_api may execute
    // it; rf_watchdog keeps table DML without the helper and every other role
    // plus PUBLIC stays denied.
    let queue_fn = "public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)";
    let api_queue: bool =
        sqlx::query_scalar("SELECT has_function_privilege('rf_api', $1, 'EXECUTE')")
            .bind(queue_fn)
            .fetch_one(&pool)
            .await
            .expect("api queue function execute");
    assert!(
        api_queue,
        "rf_api must have EXECUTE on queue_watchdog_test_alert(...)"
    );
    for role in [
        "rf_watchdog",
        "rf_backup",
        "rf_ingestor",
        "rf_live",
        "rf_maint",
        "rf_bts_matcher",
    ] {
        let allowed: bool = sqlx::query_scalar("SELECT has_function_privilege($1, $2, 'EXECUTE')")
            .bind(role)
            .bind(queue_fn)
            .fetch_one(&pool)
            .await
            .expect("role queue function execute");
        assert!(
            !allowed,
            "{role} must not have EXECUTE on queue_watchdog_test_alert(...)"
        );
    }
    let queue_public_acl: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM pg_proc p, \
                  aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl \
             WHERE p.oid = to_regprocedure($1) AND acl.grantee = 0 \
         )",
    )
    .bind(queue_fn)
    .fetch_one(&pool)
    .await
    .expect("queue function public acl");
    assert!(
        !queue_public_acl,
        "PUBLIC must not have privileges on queue_watchdog_test_alert(...)"
    );
}
