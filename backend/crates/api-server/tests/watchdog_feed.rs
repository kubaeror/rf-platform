//! Watchdog Atom feed API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test watchdog_feed -- --ignored`

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{AppState, Role, app, hash_token};

use common::{CookieJar, body_json, body_text, login_ok, request, seed_user, send, state};

const IP_ADMIN_CSRF: &str = "203.0.113.140";
const IP_CREATE: &str = "203.0.113.141";
const IP_ISOLATION: &str = "203.0.113.142";
const IP_ESCAPE: &str = "203.0.113.143";
const IP_BAD_TOKEN: &str = "203.0.113.144";
const IP_DEEP_LINKS: &str = "203.0.113.145";

const DISCORD_WEBHOOK: &str =
    "https://discord.com/api/webhooks/123456789012345678/feed_secret_endpoint_sentinel";

async fn login_as_user(
    pool: &PgPool,
    state: &AppState,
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

async fn insert_watchdog(pool: &PgPool, user_id: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code, event_types
         ) VALUES ($1, $2, 'DISCORD_WEBHOOK', $3, '1465', ARRAY['STATION_NEW'])
         RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(DISCORD_WEBHOOK)
    .fetch_one(pool)
    .await
    .expect("insert test watchdog")
}

#[allow(clippy::too_many_arguments)]
async fn insert_alert(
    pool: &PgPool,
    watchdog_id: Uuid,
    user_id: Uuid,
    event_type: &str,
    entity_type: &str,
    entity_id: &str,
    title: &str,
    body: &str,
    created_at: DateTime<Utc>,
) -> Uuid {
    let dedupe_key = hash_token(&format!(
        "feed-test:{watchdog_id}:{entity_type}:{entity_id}:{title}:{created_at}"
    ));

    sqlx::query_scalar(
        "INSERT INTO alert_events (
             watchdog_id, user_id, event_type, entity_type, entity_id,
             title, body, payload, dedupe_key, status, created_at
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7,
             '{\"payload_secret_sentinel\":\"PAYLOAD_SENTINEL\"}'::jsonb,
             $8, 'SENT', $9
         )
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(event_type)
    .bind(entity_type)
    .bind(entity_id)
    .bind(title)
    .bind(body)
    .bind(dedupe_key)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("insert test alert event")
}

async fn create_token(app: &Router, jar: &CookieJar, ip: &str) -> Value {
    let response = send(
        app,
        request(
            Method::POST,
            "/api/v1/watchdogs/feed-token",
            ip,
            jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "create token failed: {body}");
    body
}

async fn get_feed(app: &Router, feed_path: &str) -> Response {
    send(
        app,
        request(
            Method::GET,
            feed_path,
            "203.0.113.250",
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await
}

fn assert_xml_feed_headers(response: &Response) {
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/atom+xml; charset=utf-8")
    );
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        response
            .headers()
            .get("x-content-type-options")
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
}

fn valid_token_shape(token: &str) -> bool {
    let Some(suffix) = token.strip_prefix("rfwf_") else {
        return false;
    };
    (40..=100).contains(&suffix.len())
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn management_requires_auth_and_csrf(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let anonymous = CookieJar::default();

    for (method, uri) in [
        (Method::GET, "/api/v1/watchdogs/feed-token"),
        (Method::POST, "/api/v1/watchdogs/feed-token"),
        (Method::DELETE, "/api/v1/watchdogs/feed-token"),
    ] {
        let response = send(
            &app,
            request(method, uri, IP_ADMIN_CSRF, &anonymous, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized");
    }

    let (jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        IP_ADMIN_CSRF,
        "feed-csrf",
        "correct horse battery staple",
    )
    .await;

    let get = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_ADMIN_CSRF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(get.status(), StatusCode::OK);
    assert_eq!(
        body_json(get).await,
        json!({"enabled": false, "created_at": null, "last_used_at": null})
    );

    let post_without_csrf = send(
        &app,
        request(
            Method::POST,
            "/api/v1/watchdogs/feed-token",
            IP_ADMIN_CSRF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(post_without_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        body_json(post_without_csrf).await["error"]["code"],
        "forbidden"
    );

    let delete_without_csrf = send(
        &app,
        request(
            Method::DELETE,
            "/api/v1/watchdogs/feed-token",
            IP_ADMIN_CSRF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(delete_without_csrf.status(), StatusCode::FORBIDDEN);

    let created = create_token(&app, &jar, IP_ADMIN_CSRF).await;
    assert!(created["token"].as_str().is_some_and(valid_token_shape));

    for attempt in 0..2 {
        let response = send(
            &app,
            request(
                Method::DELETE,
                "/api/v1/watchdogs/feed-token",
                IP_ADMIN_CSRF,
                &jar,
                true,
                None,
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::NO_CONTENT,
            "DELETE must be idempotent (attempt {attempt})"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn create_hides_token_and_rotates_or_revokes_it(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &pool,
        &state,
        &app,
        IP_CREATE,
        "feed-create",
        "correct horse battery staple",
    )
    .await;
    let watchdog_id = insert_watchdog(&pool, user_id, "Feed watchdog").await;
    let created_at = Utc::now() - Duration::minutes(5);
    insert_alert(
        &pool,
        watchdog_id,
        user_id,
        "STATION_NEW",
        "STATION",
        "00000000-0000-0000-0000-000000000001",
        "Nowa stacja",
        "Stacja została dodana.",
        created_at,
    )
    .await;

    let initial = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(initial.status(), StatusCode::OK);
    assert_eq!(
        body_json(initial).await,
        json!({"enabled": false, "created_at": null, "last_used_at": null})
    );

    let first = create_token(&app, &jar, IP_CREATE).await;
    let first_token = first["token"].as_str().expect("raw token").to_string();
    let first_path = first["feed_path"].as_str().expect("feed path").to_string();
    assert!(valid_token_shape(&first_token), "{first_token}");
    assert_eq!(first_token.len(), 48);
    assert_eq!(
        first_path,
        format!("/api/v1/feeds/watchdogs/{first_token}.atom")
    );
    let first_created_at = first["created_at"]
        .as_str()
        .expect("created_at")
        .to_string();

    let stored_hash: String =
        sqlx::query_scalar("SELECT token_hash FROM watchdog_feed_tokens WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("stored token hash");
    assert_eq!(stored_hash, hash_token(&first_token));
    assert_eq!(stored_hash.len(), 64);
    assert_ne!(stored_hash, first_token);

    let status_response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status_response.status(), StatusCode::OK);
    let status_text = body_text(status_response).await;
    let status: Value = serde_json::from_str(&status_text).expect("status json");
    assert_eq!(status["enabled"], true);
    assert_eq!(status["created_at"], first_created_at);
    assert_eq!(status["last_used_at"], Value::Null);
    assert!(!status_text.contains(&first_token), "{status_text}");
    assert!(!status_text.contains(&stored_hash), "{status_text}");
    assert!(!status_text.contains("token"), "{status_text}");
    assert!(!status_text.contains("hash"), "{status_text}");

    let feed_response = get_feed(&app, &first_path).await;
    assert_eq!(feed_response.status(), StatusCode::OK);
    assert_xml_feed_headers(&feed_response);
    let xml = body_text(feed_response).await;
    assert!(xml.contains("<title>RF Platform — alerty</title>"), "{xml}");
    assert!(
        xml.contains("<id>urn:rf-platform:feeds:watchdogs</id>"),
        "{xml}"
    );
    assert!(xml.contains(&format!("<link rel=\"self\" href=\"{first_path}\"/>")));
    assert!(xml.contains("<title>Nowa stacja</title>"));
    assert!(xml.contains("<author><name>RF Platform</name></author>"));

    let status_after_feed = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            false,
            None,
        ),
    )
    .await;
    let status_after_feed = body_json(status_after_feed).await;
    assert!(status_after_feed["last_used_at"].as_str().is_some());

    let rotated = create_token(&app, &jar, IP_CREATE).await;
    let rotated_token = rotated["token"]
        .as_str()
        .expect("rotated token")
        .to_string();
    let rotated_path = rotated["feed_path"]
        .as_str()
        .expect("rotated path")
        .to_string();
    assert!(valid_token_shape(&rotated_token));
    assert_ne!(rotated_token, first_token);
    assert_ne!(rotated_path, first_path);

    let row_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM watchdog_feed_tokens WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("token row count");
    assert_eq!(row_count, 1, "rotation must keep one token per user");

    let old_feed = get_feed(&app, &first_path).await;
    assert_eq!(old_feed.status(), StatusCode::NOT_FOUND);
    let old_body = body_json(old_feed).await;
    assert_eq!(old_body["error"]["code"], "not_found");
    assert!(!old_body.to_string().contains(&first_token));

    let status_after_rotation = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            false,
            None,
        ),
    )
    .await;
    let status_after_rotation = body_json(status_after_rotation).await;
    assert_eq!(
        status_after_rotation["created_at"], rotated["created_at"],
        "rotation exposes the new creation time"
    );
    assert_eq!(
        status_after_rotation["last_used_at"],
        Value::Null,
        "rotation clears the last-used time"
    );

    let new_feed = get_feed(&app, &rotated_path).await;
    assert_eq!(new_feed.status(), StatusCode::OK);
    assert_xml_feed_headers(&new_feed);

    let deleted = send(
        &app,
        request(
            Method::DELETE,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let revoked_feed = get_feed(&app, &rotated_path).await;
    assert_eq!(revoked_feed.status(), StatusCode::NOT_FOUND);
    assert_eq!(body_json(revoked_feed).await["error"]["code"], "not_found");

    let revoked_status = send(
        &app,
        request(
            Method::GET,
            "/api/v1/watchdogs/feed-token",
            IP_CREATE,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        body_json(revoked_status).await,
        json!({"enabled": false, "created_at": null, "last_used_at": null})
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn feed_returns_only_owner_alerts_newest_first_up_to_50(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar_a, user_a) = login_as_user(
        &pool,
        &state,
        &app,
        IP_ISOLATION,
        "feed-owner-a",
        "correct horse battery staple",
    )
    .await;
    let (jar_b, user_b) = login_as_user(
        &pool,
        &state,
        &app,
        IP_ISOLATION,
        "feed-owner-b",
        "correct horse battery staple",
    )
    .await;

    let watchdog_a = insert_watchdog(&pool, user_a, "A watchdog").await;
    let watchdog_b = insert_watchdog(&pool, user_b, "B watchdog").await;
    let base = DateTime::parse_from_rfc3339("2026-12-10T08:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    for index in 0..55 {
        insert_alert(
            &pool,
            watchdog_a,
            user_a,
            "STATION_NEW",
            "STATION",
            "00000000-0000-0000-0000-000000000001",
            &format!("A event {index}"),
            &format!("Body A {index}"),
            base + Duration::minutes(index),
        )
        .await;
    }
    insert_alert(
        &pool,
        watchdog_b,
        user_b,
        "STATION_NEW",
        "STATION",
        "00000000-0000-0000-0000-000000000002",
        "B only secret alert",
        "Body B",
        base + Duration::days(1),
    )
    .await;

    let token_a = create_token(&app, &jar_a, IP_ISOLATION).await;
    let path_a = token_a["feed_path"].as_str().unwrap().to_string();
    let token_b = create_token(&app, &jar_b, IP_ISOLATION).await;
    let path_b = token_b["feed_path"].as_str().unwrap().to_string();

    let feed_a = get_feed(&app, &path_a).await;
    assert_eq!(feed_a.status(), StatusCode::OK);
    let xml_a = body_text(feed_a).await;
    assert_eq!(
        xml_a.matches("<entry>").count(),
        50,
        "the feed must cap entries at 50"
    );
    assert!(
        xml_a.contains("<title>A event 54</title>"),
        "newest event must be present"
    );
    assert!(
        xml_a.contains("<title>A event 5</title>"),
        "50th newest event must be present"
    );
    assert!(
        !xml_a.contains("<title>A event 4</title>"),
        "events older than the 50 newest must be excluded"
    );
    assert!(!xml_a.contains("B only secret alert"));
    assert!(!xml_a.contains("Body B"));
    let newest_position = xml_a.find("<title>A event 54</title>").unwrap();
    let next_position = xml_a.find("<title>A event 53</title>").unwrap();
    assert!(
        newest_position < next_position,
        "entries must be ordered newest first"
    );
    assert!(xml_a.contains(&format!(
        "<updated>{}</updated>",
        (base + Duration::minutes(54)).to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    )));

    let feed_b = get_feed(&app, &path_b).await;
    assert_eq!(feed_b.status(), StatusCode::OK);
    let xml_b = body_text(feed_b).await;
    assert_eq!(xml_b.matches("<entry>").count(), 1);
    assert!(xml_b.contains("B only secret alert"));
    assert!(!xml_b.contains("A event 54"));
    assert!(!xml_b.contains("Body A"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn feed_escapes_xml_and_never_leaks_internal_fields(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &pool,
        &state,
        &app,
        IP_ESCAPE,
        "feed-escape",
        "correct horse battery staple",
    )
    .await;
    let watchdog_id = insert_watchdog(&pool, user_id, "Escape watchdog").await;
    let dedupe_key = hash_token("escaping-dedupe-sentinel");
    let created_at = DateTime::parse_from_rfc3339("2026-12-12T09:30:00Z")
        .unwrap()
        .with_timezone(&Utc);

    sqlx::query(
        "INSERT INTO alert_events (
             watchdog_id, user_id, event_type, entity_type, entity_id,
             title, body, payload, dedupe_key, status, created_at
         ) VALUES (
             $1, $2, 'TEST', 'TEST', $3, $4, $5,
             jsonb_build_object('payload_secret_sentinel', 'PAYLOAD_SENTINEL'),
             $6, 'SENT', $7
         )",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind("watchdog-entity-id")
    .bind("Alert <x> & \"q\" 'a' \u{0001}\u{0008}")
    .bind("Body & <y> \"z\" 'b' \u{000B}\u{001F}")
    .bind(&dedupe_key)
    .bind(created_at)
    .execute(&pool)
    .await
    .expect("insert escaping alert");

    let token = create_token(&app, &jar, IP_ESCAPE).await;
    let feed_path = token["feed_path"].as_str().unwrap().to_string();
    let response = get_feed(&app, &feed_path).await;
    assert_eq!(response.status(), StatusCode::OK);
    let xml = body_text(response).await;

    assert!(
        xml.contains("<title>Alert &lt;x&gt; &amp; &quot;q&quot; &apos;a&apos; </title>"),
        "{xml}"
    );
    assert!(
        xml.contains("<summary>Body &amp; &lt;y&gt; &quot;z&quot; &apos;b&apos; </summary>"),
        "{xml}"
    );
    for control in ['\u{0001}', '\u{0008}', '\u{000B}', '\u{001F}'] {
        assert!(
            !xml.contains(control),
            "raw control char {control:?} leaked"
        );
    }
    assert!(!xml.contains(DISCORD_WEBHOOK), "endpoint leaked: {xml}");
    assert!(!xml.contains("feed_secret_endpoint_sentinel"), "{xml}");
    assert!(!xml.contains("PAYLOAD_SENTINEL"), "payload leaked: {xml}");
    assert!(!xml.contains(&dedupe_key), "dedupe key leaked: {xml}");
    assert!(
        !xml.contains(&user_id.to_string()),
        "user_id leaked into feed: {xml}"
    );
    assert!(!xml.contains("dedupe_key"), "{xml}");
    assert!(!xml.contains("payload"), "{xml}");
    assert!(!xml.contains("target_endpoint"), "{xml}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn feed_returns_404_json_for_bad_unknown_and_revoked_tokens(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        IP_BAD_TOKEN,
        "feed-bad-token",
        "correct horse battery staple",
    )
    .await;

    let unknown = format!("rfwf_{}", "Z".repeat(43));
    let long = format!("rfwf_{}", "Z".repeat(101));
    let short = "rfwf_short";
    let token = create_token(&app, &jar, IP_BAD_TOKEN).await;
    let revoked_token = token["token"].as_str().unwrap().to_string();

    let delete = send(
        &app,
        request(
            Method::DELETE,
            "/api/v1/watchdogs/feed-token",
            IP_BAD_TOKEN,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    for path in [
        "/api/v1/feeds/watchdogs/not-a-token.atom".to_string(),
        format!("/api/v1/feeds/watchdogs/{short}.atom"),
        format!("/api/v1/feeds/watchdogs/{long}.atom"),
        format!("/api/v1/feeds/watchdogs/{unknown}.atom"),
        format!("/api/v1/feeds/watchdogs/{revoked_token}.atom"),
        // Valid shape but missing the required `.atom` suffix.
        format!("/api/v1/feeds/watchdogs/{unknown}"),
    ] {
        let response = get_feed(&app, &path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "not_found", "{path}: {body}");
        assert_eq!(body["error"]["message"], "feed not found");
        assert!(!body.to_string().contains(&unknown));
        assert!(!body.to_string().contains(&revoked_token));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn feed_deep_links_follow_entity_types_and_public_base_url(pool: PgPool) {
    let base_state = state(pool.clone());
    let mut config = (*base_state.config).clone();
    config.public_base_url = Some("https://rf.example/".to_string());
    let state = AppState {
        config: Arc::new(config),
        ..base_state
    };
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &pool,
        &state,
        &app,
        IP_DEEP_LINKS,
        "feed-deep-links",
        "correct horse battery staple",
    )
    .await;
    let watchdog_id = insert_watchdog(&pool, user_id, "Deep link watchdog").await;

    let station_id = Uuid::parse_str("00000000-0000-0000-0000-0000000000aa").unwrap();
    let channel_station = Uuid::parse_str("00000000-0000-0000-0000-0000000000bb").unwrap();
    let repeater_id = Uuid::parse_str("00000000-0000-0000-0000-0000000000cc").unwrap();
    let base = DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let cases = [
        (
            "STATION_NEW",
            "STATION",
            station_id.to_string(),
            base + Duration::minutes(4),
        ),
        (
            "CHANNEL_NEW",
            "CHANNEL",
            format!("{channel_station}:145500000-FM"),
            base + Duration::minutes(3),
        ),
        (
            "REPEATER_NEW",
            "REPEATER",
            repeater_id.to_string(),
            base + Duration::minutes(2),
        ),
        (
            "BTS_NEW",
            "BTS_SITE",
            "uke:0123456789abcdef".to_string(),
            base + Duration::minutes(1),
        ),
        (
            "SATELLITE_PASS",
            "SATELLITE",
            "25544".to_string(),
            base + Duration::seconds(30),
        ),
        (
            "SATELLITE_PASS",
            "SATELLITE",
            "0".to_string(),
            base - Duration::seconds(30),
        ),
        ("TEST", "TEST", "watchdog-entity".to_string(), base),
    ];

    for (index, (event_type, entity_type, entity_id, created_at)) in cases.iter().enumerate() {
        insert_alert(
            &pool,
            watchdog_id,
            user_id,
            event_type,
            entity_type,
            entity_id,
            &format!("Deep link {index}"),
            "Body",
            *created_at,
        )
        .await;
    }

    let token = create_token(&app, &jar, IP_DEEP_LINKS).await;
    let raw_token = token["token"].as_str().unwrap();
    let feed_path = token["feed_path"].as_str().unwrap().to_string();
    let response = get_feed(&app, &feed_path).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_xml_feed_headers(&response);
    let xml = body_text(response).await;

    assert!(
        xml.contains(&format!(
            "<link rel=\"self\" href=\"https://rf.example{feed_path}\"/>"
        )),
        "{xml}"
    );
    assert!(
        xml.contains(&format!(
            "<link rel=\"alternate\" href=\"https://rf.example/map?station={station_id}\"/>"
        )),
        "{xml}"
    );
    assert!(
        xml.contains(&format!(
            "<link rel=\"alternate\" href=\"https://rf.example/map?station={channel_station}\"/>"
        )),
        "{xml}"
    );
    assert!(
        xml.contains(&format!(
            "<link rel=\"alternate\" href=\"https://rf.example/map?live=repeater%3A{repeater_id}\"/>"
        )),
        "{xml}"
    );
    assert!(
        xml.contains(
            "<link rel=\"alternate\" href=\"https://rf.example/bts?site=uke%3A0123456789abcdef\"/>"
        ),
        "{xml}"
    );
    assert!(
        xml.contains(
            "<link rel=\"alternate\" href=\"https://rf.example/open-data/satellites?sat=25544\"/>"
        ),
        "{xml}"
    );
    assert!(
        !xml.contains("sat=0"),
        "invalid satellite id must fall back without emitting sat=0"
    );
    assert!(
        xml.contains("<link rel=\"alternate\" href=\"https://rf.example/watchdogs\"/>"),
        "{xml}"
    );
    assert_eq!(xml.matches("<entry>").count(), 7);
    assert_eq!(
        xml.matches("<author><name>RF Platform</name></author>")
            .count(),
        7
    );
    assert!(xml.contains(&format!(
        "<updated>{}</updated>",
        (base + Duration::minutes(4)).to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    )));
    assert!(xml.contains("<id>urn:rf-platform:feeds:watchdogs</id>"));
    assert!(raw_token.starts_with("rfwf_"));
    assert!(
        !xml.contains(&user_id.to_string()),
        "feed must not expose owner user_id"
    );
}
