//! Atom alert feed and its rotating per-user token management.
//!
//! Management routes (`/api/v1/watchdogs/feed-token`) are mounted in the
//! protected router, so authentication and CSRF are enforced by the shared
//! middleware. The public feed route (`/api/v1/feeds/watchdogs/{token}.atom`)
//! is mounted beside `auth::public_router` and is intentionally outside auth
//! and CSRF: feed readers cannot send cookies or CSRF headers. The raw token is
//! returned only once from POST, is never logged or returned by GET, and is
//! stored only as its SHA-256 hex hash.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::Response;
use axum::routing::get;
use axum::{Extension, Json, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use uuid::Uuid;

use crate::AppState;
use crate::auth::hash_token;
use crate::db::watchdog_feed::{self, FeedAlertEvent};
use crate::error::ApiError;
use crate::export::xml_escape;
use crate::models::{CurrentUser, WatchdogFeedTokenCreated, WatchdogFeedTokenStatus};

const FEED_CONTENT_TYPE: &str = "application/atom+xml; charset=utf-8";
const FEED_TITLE: &str = "RF Platform — alerty";
const FEED_ID: &str = "urn:rf-platform:feeds:watchdogs";
const FEED_AUTHOR: &str = "RF Platform";
const FALLBACK_FEED_PATH: &str = "/watchdogs";
pub(crate) const FEED_PATH_PREFIX: &str = "/api/v1/feeds/watchdogs/";

/// Mask the feed token segment in a raw request path with `marker`.
///
/// Shared by the request-log route normalizer and the tracing URI redactor so
/// both mask the same paths. Anything after `/api/v1/feeds/watchdogs/` is
/// treated as an opaque token segment and replaced with `marker`; this does
/// not rely on literal `.atom`, so percent-encoded suffixes (`%2Eatom`,
/// `.a%74om`), percent-encoded token characters, or stray slashes cannot leak
/// the raw token. When the decoded remainder ends in the exact `.atom` suffix
/// the redacted path keeps that suffix (e.g. `/api/v1/feeds/watchdogs/[redacted].atom`);
/// otherwise it keeps no suffix (e.g. `/api/v1/feeds/watchdogs/[redacted]`).
pub(crate) fn redact_feed_token_path(path: &str, marker: &str) -> String {
    let Some(rest) = path.strip_prefix(FEED_PATH_PREFIX) else {
        return path.to_string();
    };
    if rest.is_empty() {
        return path.to_string();
    }
    let suffix = if decoded_ends_with_atom(rest) {
        ".atom"
    } else {
        ""
    };
    format!("{FEED_PATH_PREFIX}{marker}{suffix}")
}

fn decoded_ends_with_atom(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
        {
            decoded.push((high << 4) | low);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    decoded.ends_with(b".atom")
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Redact the bearer token from a public Atom feed request URI for tracing.
///
/// Masks the token segment after `/api/v1/feeds/watchdogs/` with
/// `<redacted>` using [`redact_feed_token_path`] (matching percent-encoded
/// variants too) and preserves any query string; other URIs are unchanged.
pub(crate) fn redact_feed_token_uri(uri: &str) -> String {
    let split = uri.find(['?', '#']);
    let (path, suffix) = match split {
        Some(index) => uri.split_at(index),
        None => (uri, ""),
    };
    format!("{}{}", redact_feed_token_path(path, "<redacted>"), suffix)
}

pub fn management_router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/watchdogs/feed-token",
        get(get_feed_token)
            .post(create_feed_token)
            .delete(delete_feed_token),
    )
}

pub fn public_router() -> Router<AppState> {
    // Axum 0.8 does not accept a static `.atom` suffix in the route pattern,
    // so the final segment is validated and stripped in `get_feed`.
    Router::new().route("/api/v1/feeds/watchdogs/{token}", get(get_feed))
}

pub async fn get_feed_token(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<WatchdogFeedTokenStatus>, ApiError> {
    let status = watchdog_feed::get_feed_token(&state.db, user.id).await?;

    Ok(Json(match status {
        Some(row) => WatchdogFeedTokenStatus {
            enabled: true,
            created_at: Some(row.created_at),
            last_used_at: row.last_used_at,
        },
        None => WatchdogFeedTokenStatus {
            enabled: false,
            created_at: None,
            last_used_at: None,
        },
    }))
}

pub async fn create_feed_token(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<(StatusCode, Json<WatchdogFeedTokenCreated>), ApiError> {
    let token = watchdog_feed::new_feed_token();
    let token_hash = hash_token(&token);
    let created_at = watchdog_feed::upsert_feed_token(&state.db, user.id, &token_hash).await?;
    let feed_path = watchdog_feed::feed_path(&token);

    Ok((
        StatusCode::CREATED,
        Json(WatchdogFeedTokenCreated {
            token,
            feed_path,
            created_at,
        }),
    ))
}

pub async fn delete_feed_token(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<StatusCode, ApiError> {
    watchdog_feed::delete_feed_token(&state.db, user.id).await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_feed(
    State(state): State<AppState>,
    Path(segment): Path<String>,
) -> Result<Response, ApiError> {
    let Some(token) = segment.strip_suffix(".atom") else {
        return Err(feed_not_found());
    };
    if !watchdog_feed::valid_feed_token_format(token) {
        return Err(feed_not_found());
    }

    let token_hash = hash_token(token);
    let Some(user_id) = watchdog_feed::resolve_and_touch_feed_token(&state.db, &token_hash).await?
    else {
        return Err(feed_not_found());
    };

    let events = watchdog_feed::list_feed_alerts(&state.db, user_id).await?;
    let body = render_atom_feed(
        token,
        state.config.public_base_url.as_deref(),
        &events,
        Utc::now(),
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, FEED_CONTENT_TYPE)
        .header(CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(body))
        .map_err(|_| ApiError::internal("feed response unavailable"))
}

fn feed_not_found() -> ApiError {
    ApiError::not_found("feed not found")
}

fn rfc3339(timestamp: DateTime<Utc>) -> String {
    timestamp.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// Escape text or an attribute for XML 1.0 using the shared export helper
/// (which escapes reserved characters and drops invalid XML control chars).
fn xml_text(value: &str) -> String {
    xml_escape(value)
}

fn with_base(public_base_url: Option<&str>, path: &str) -> String {
    match public_base_url
        .map(str::trim)
        .filter(|base| !base.is_empty())
    {
        Some(base) => format!("{}{}", base.trim_end_matches('/'), path),
        None => path.to_string(),
    }
}

fn station_path(entity_id: &str) -> String {
    let trimmed = entity_id.trim();
    let station_id = Uuid::parse_str(trimmed).ok().or_else(|| {
        trimmed
            .split_once(':')
            .and_then(|(prefix, _)| Uuid::parse_str(prefix).ok())
    });

    match station_id {
        Some(id) => format!("/map?station={id}"),
        None => FALLBACK_FEED_PATH.to_string(),
    }
}

fn bts_path(site_key: &str) -> String {
    let site_key = site_key.trim();
    if site_key.is_empty() {
        return FALLBACK_FEED_PATH.to_string();
    }

    let encoded: String = url::form_urlencoded::byte_serialize(site_key.as_bytes()).collect();
    format!("/bts?site={encoded}")
}

/// Validate a NORAD catalog id as a positive integer and build the satellite
/// detail drawer deep link. Invalid/missing ids fall back to the dashboard.
fn satellite_path(entity_id: &str) -> String {
    match entity_id.trim().parse::<i64>() {
        Ok(norad_id) if norad_id > 0 => format!("/open-data/satellites?sat={norad_id}"),
        _ => FALLBACK_FEED_PATH.to_string(),
    }
}

/// Map an alert event entity to the same frontend deep links the watchdog bot
/// puts in alert bodies, falling back to `/watchdogs` for TEST and unknown
/// entities. The result is prefixed with `PUBLIC_BASE_URL` when configured.
fn alert_deep_link(public_base_url: Option<&str>, entity_type: &str, entity_id: &str) -> String {
    let path = match entity_type.trim().to_ascii_uppercase().as_str() {
        "STATION" | "CHANNEL" => station_path(entity_id),
        "REPEATER" => match Uuid::parse_str(entity_id.trim()) {
            // Canonical percent-encoded colon matches the bot matcher helper
            // and is decoded back to `repeater:<uuid>` by URLSearchParams.
            Ok(id) => format!("/map?live=repeater%3A{id}"),
            Err(_) => FALLBACK_FEED_PATH.to_string(),
        },
        "BTS_SITE" => bts_path(entity_id),
        "SATELLITE" | "SATELLITE_PASS" => satellite_path(entity_id),
        _ => FALLBACK_FEED_PATH.to_string(),
    };

    with_base(public_base_url, &path)
}

fn render_atom_feed(
    token: &str,
    public_base_url: Option<&str>,
    events: &[FeedAlertEvent],
    now: DateTime<Utc>,
) -> String {
    let self_href = with_base(public_base_url, &watchdog_feed::feed_path(token));
    let updated = events.first().map(|event| event.created_at).unwrap_or(now);

    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    output.push_str("<feed xmlns=\"http://www.w3.org/2005/Atom\" xml:lang=\"pl\">\n");
    output.push_str(&format!("  <title>{}</title>\n", xml_text(FEED_TITLE)));
    output.push_str(&format!("  <id>{FEED_ID}</id>\n"));
    output.push_str(&format!("  <updated>{}</updated>\n", rfc3339(updated)));
    output.push_str(&format!(
        "  <link rel=\"self\" href=\"{}\"/>\n",
        xml_text(&self_href)
    ));

    for event in events {
        let deep_link = alert_deep_link(public_base_url, &event.entity_type, &event.entity_id);
        output.push_str("  <entry>\n");
        output.push_str(&format!(
            "    <id>urn:rf-platform:alert:{}</id>\n",
            event.id
        ));
        output.push_str(&format!("    <title>{}</title>\n", xml_text(&event.title)));
        output.push_str(&format!(
            "    <updated>{}</updated>\n",
            rfc3339(event.created_at)
        ));
        output.push_str(&format!(
            "    <summary>{}</summary>\n",
            xml_text(&event.body)
        ));
        output.push_str(&format!(
            "    <link rel=\"alternate\" href=\"{}\"/>\n",
            xml_text(&deep_link)
        ));
        output.push_str(&format!(
            "    <author><name>{FEED_AUTHOR}</name></author>\n"
        ));
        output.push_str("  </entry>\n");
    }

    output.push_str("</feed>\n");
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(
        id: Uuid,
        entity_type: &str,
        entity_id: &str,
        title: &str,
        body: &str,
        created_at: DateTime<Utc>,
    ) -> FeedAlertEvent {
        FeedAlertEvent {
            id,
            entity_type: entity_type.to_string(),
            entity_id: entity_id.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            created_at,
        }
    }

    #[test]
    fn tracing_redacts_feed_token_from_request_uri() {
        assert_eq!(
            redact_feed_token_uri("/api/v1/feeds/watchdogs/rfwf_secret-token_123.atom"),
            "/api/v1/feeds/watchdogs/<redacted>.atom"
        );
        assert_eq!(
            redact_feed_token_uri("/api/v1/feeds/watchdogs/rfwf_secret.atom?limit=5"),
            "/api/v1/feeds/watchdogs/<redacted>.atom?limit=5"
        );
        // Percent-encoded suffix/token variants must never leak the raw token.
        for uri in [
            "/api/v1/feeds/watchdogs/rfwf_secret%2Eatom",
            "/api/v1/feeds/watchdogs/rfwf_secret.a%74om",
            "/api/v1/feeds/watchdogs/%72fwf_secret%2Eatom",
            "/api/v1/feeds/watchdogs/rfwf%2Fsecret%2E%61tom",
        ] {
            assert_eq!(
                redact_feed_token_uri(uri),
                "/api/v1/feeds/watchdogs/<redacted>.atom",
                "{uri} must be masked"
            );
        }
        assert_eq!(
            redact_feed_token_uri("/api/v1/feeds/watchdogs/rfwf_secret%2Eatom?limit=5"),
            "/api/v1/feeds/watchdogs/<redacted>.atom?limit=5"
        );
        // Any non-empty segment under the feed prefix is treated as an opaque
        // token and masked, even without a literal or encoded `.atom` suffix.
        assert_eq!(
            redact_feed_token_uri("/api/v1/feeds/watchdogs/not-a-token"),
            "/api/v1/feeds/watchdogs/<redacted>"
        );
        assert_eq!(
            redact_feed_token_uri("/api/v1/watchdogs/feed-token"),
            "/api/v1/watchdogs/feed-token"
        );
        assert_eq!(
            redact_feed_token_uri("/api/v1/feeds/watchdogs/"),
            "/api/v1/feeds/watchdogs/"
        );
    }

    #[test]
    fn xml_escaping_covers_reserved_characters_and_invalid_control_chars() {
        assert_eq!(
            xml_text("A & B <x> \"q\" 'a'"),
            "A &amp; B &lt;x&gt; &quot;q&quot; &apos;a&apos;"
        );
        assert_eq!(xml_text("line\nbreak\ttab"), "line\nbreak\ttab");
        assert_eq!(xml_text("bad\u{0000}\u{0001}\u{0008}\u{000B}end"), "badend");
        assert_eq!(xml_text("keep \u{FFFD}"), "keep \u{FFFD}");
    }

    #[test]
    fn deep_links_follow_the_watchdog_bot_entity_mapping() {
        let station = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        let channel = format!("{station}:145500000-FM");
        let site = "uke:0123456789abcdef";

        assert_eq!(
            alert_deep_link(None, "STATION", &station.to_string()),
            format!("/map?station={station}")
        );
        assert_eq!(
            alert_deep_link(None, "CHANNEL", &channel),
            format!("/map?station={station}")
        );
        assert_eq!(
            alert_deep_link(None, "REPEATER", &station.to_string()),
            format!("/map?live=repeater%3A{station}")
        );
        assert_eq!(
            alert_deep_link(None, "BTS_SITE", site),
            "/bts?site=uke%3A0123456789abcdef"
        );
        assert_eq!(
            alert_deep_link(None, "SATELLITE", "25544"),
            "/open-data/satellites?sat=25544"
        );
        assert_eq!(
            alert_deep_link(Some("https://rf.example/"), "SATELLITE_PASS", " 43013 "),
            "https://rf.example/open-data/satellites?sat=43013"
        );
        for invalid in [
            "",
            " ",
            "0",
            "-25544",
            "25544abc",
            "25544?x=1",
            "12.5",
            "not-a-norad",
            "999999999999999999999999999999",
        ] {
            assert_eq!(
                alert_deep_link(Some("https://rf.example"), "SATELLITE", invalid),
                "https://rf.example/watchdogs",
                "invalid satellite id {invalid:?} must fall back safely"
            );
        }
        assert_eq!(alert_deep_link(None, "TEST", "anything"), "/watchdogs");
        assert_eq!(alert_deep_link(None, "STATION", "not-a-uuid"), "/watchdogs");
        assert_eq!(
            alert_deep_link(None, "REPEATER", "not-a-uuid"),
            "/watchdogs"
        );

        assert_eq!(
            alert_deep_link(Some("https://rf.example/"), "BTS_SITE", site),
            "https://rf.example/bts?site=uke%3A0123456789abcdef"
        );
    }

    #[test]
    fn atom_feed_renders_structure_escaping_and_self_link() {
        let station = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        let event_id = Uuid::parse_str("00000000-0000-0000-0000-00000000000a").unwrap();
        let created = DateTime::parse_from_rfc3339("2026-12-17T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let events = vec![event(
            event_id,
            "STATION",
            &station.to_string(),
            "Alert <x> & \"q\" 'a' \u{0001}",
            "Body & <y> \u{0008}",
            created,
        )];

        let xml = render_atom_feed("rfwf_test", Some("https://rf.example/"), &events, created);

        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("<feed xmlns=\"http://www.w3.org/2005/Atom\" xml:lang=\"pl\">"));
        assert!(xml.contains("<title>RF Platform — alerty</title>"));
        assert!(xml.contains("<id>urn:rf-platform:feeds:watchdogs</id>"));
        assert!(xml.contains("<updated>2026-12-17T10:00:00Z</updated>"));
        assert!(xml.contains(
            "<link rel=\"self\" href=\"https://rf.example/api/v1/feeds/watchdogs/rfwf_test.atom\"/>"
        ));
        assert!(xml.contains(&format!("<id>urn:rf-platform:alert:{event_id}</id>")));
        assert!(xml.contains("<title>Alert &lt;x&gt; &amp; &quot;q&quot; &apos;a&apos; </title>"));
        assert!(xml.contains("<summary>Body &amp; &lt;y&gt; </summary>"));
        assert!(!xml.contains('\u{0001}'));
        assert!(!xml.contains('\u{0008}'));
        assert!(xml.contains(&format!(
            "<link rel=\"alternate\" href=\"https://rf.example/map?station={station}\"/>"
        )));
        assert!(xml.contains("<author><name>RF Platform</name></author>"));

        let relative = render_atom_feed("rfwf_test", None, &[], created);
        assert!(
            relative
                .contains("<link rel=\"self\" href=\"/api/v1/feeds/watchdogs/rfwf_test.atom\"/>")
        );
        assert!(relative.contains("<updated>2026-12-17T10:00:00Z</updated>"));
        assert!(!relative.contains("<entry>"));
    }
}
