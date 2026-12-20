//! WebPush configuration and subscription management.
//!
//! Every route is mounted in the protected router, so authentication and CSRF
//! are enforced by the shared middleware. Responses never include the full
//! push endpoint or the p256dh/auth keys.

use std::net::IpAddr;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use url::{Host, Url};
use uuid::Uuid;

use crate::AppState;
use crate::db::push;
use crate::error::ApiError;
use crate::models::{
    CurrentUser, PushConfigResponse, PushSubscriptionCreateRequest, PushSubscriptionsResponse,
    PushUnsubscribeRequest,
};

const MAX_USER_AGENT_CHARS: usize = 512;
const MIN_ENDPOINT_CHARS: usize = 12;
const MAX_ENDPOINT_CHARS: usize = 2048;
const MIN_P256DH_CHARS: usize = 16;
const MAX_P256DH_CHARS: usize = 256;
const MIN_AUTH_CHARS: usize = 8;
const MAX_AUTH_CHARS: usize = 128;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/push/config", get(get_push_config))
        .route(
            "/api/v1/push/subscriptions",
            get(list_subscriptions).post(create_subscription),
        )
        .route(
            "/api/v1/push/subscriptions/{id}",
            delete(delete_subscription),
        )
        .route("/api/v1/push/unsubscribe", post(unsubscribe))
}

pub async fn get_push_config(
    State(state): State<AppState>,
    Extension(_user): Extension<CurrentUser>,
) -> Json<PushConfigResponse> {
    let enabled = state.config.webpush_enabled();
    Json(PushConfigResponse {
        enabled,
        vapid_public_key: enabled
            .then(|| state.config.webpush_public_key.clone())
            .flatten(),
    })
}

pub async fn list_subscriptions(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<PushSubscriptionsResponse>, ApiError> {
    let items = push::list_subscriptions(&state.db, user.id).await?;
    Ok(Json(PushSubscriptionsResponse { items }))
}

pub async fn create_subscription(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<PushSubscriptionCreateRequest>,
) -> Result<(StatusCode, Json<crate::models::PushSubscriptionSummary>), ApiError> {
    if !state.config.webpush_enabled() {
        return Err(ApiError::service_unavailable_with_code(
            "webpush_not_configured",
            "WebPush is not configured on this server",
        ));
    }

    let endpoint = validate_endpoint(&payload.endpoint)?;
    validate_key(
        "keys.p256dh",
        &payload.keys.p256dh,
        MIN_P256DH_CHARS,
        MAX_P256DH_CHARS,
    )?;
    validate_key(
        "keys.auth",
        &payload.keys.auth,
        MIN_AUTH_CHARS,
        MAX_AUTH_CHARS,
    )?;
    let user_agent = normalize_user_agent(payload.user_agent.as_deref());

    let row = push::upsert_subscription(
        &state.db,
        user.id,
        &endpoint,
        &payload.keys.p256dh,
        &payload.keys.auth,
        user_agent.as_deref(),
    )
    .await?
    .ok_or_else(|| {
        ApiError::conflict_with_code(
            "push_subscription_limit_reached",
            format!(
                "push subscription limit of {} per user reached",
                push::MAX_SUBSCRIPTIONS_PER_USER
            ),
        )
    })?;

    Ok((StatusCode::CREATED, Json(row.to_summary())))
}

pub async fn delete_subscription(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    if push::delete_subscription(&state.db, user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("push subscription not found"))
    }
}

pub async fn unsubscribe(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<PushUnsubscribeRequest>,
) -> Result<StatusCode, ApiError> {
    let endpoint = payload.endpoint.trim();
    if !endpoint.is_empty() {
        push::delete_subscription_by_endpoint(&state.db, user.id, endpoint).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

fn invalid_subscription(message: impl Into<String>) -> ApiError {
    ApiError::unprocessable_with_code("invalid_push_subscription", message)
}

fn validate_endpoint(raw: &str) -> Result<String, ApiError> {
    let endpoint = raw.trim();
    let length = endpoint.chars().count();
    if !(MIN_ENDPOINT_CHARS..=MAX_ENDPOINT_CHARS).contains(&length) {
        return Err(invalid_subscription(
            "endpoint must be between 12 and 2048 characters",
        ));
    }
    if !endpoint.starts_with("https://") {
        return Err(invalid_subscription("endpoint must use lowercase https://"));
    }

    let url = Url::parse(endpoint)
        .map_err(|_| invalid_subscription("endpoint must be a valid https URL"))?;
    if url.scheme() != "https" {
        return Err(invalid_subscription("endpoint must use https"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid_subscription(
            "endpoint must not include credentials",
        ));
    }
    if url.port().is_some() {
        return Err(invalid_subscription(
            "endpoint must not use a non-standard port",
        ));
    }

    let host = match url.host() {
        Some(Host::Domain(domain)) => domain.to_ascii_lowercase(),
        Some(Host::Ipv4(_)) | Some(Host::Ipv6(_)) => {
            return Err(invalid_subscription(
                "endpoint host must not be an IP literal",
            ));
        }
        None => {
            return Err(invalid_subscription("endpoint must include a host"));
        }
    };

    // Reject IP literals explicitly even if a future parser returns the host
    // as a string; the allowlist below would reject them too.
    if host.parse::<IpAddr>().is_ok() || !allowlisted_host(&host) {
        return Err(invalid_subscription(
            "endpoint host is not an allowed push service",
        ));
    }

    Ok(endpoint.to_string())
}

fn allowlisted_host(host: &str) -> bool {
    matches!(
        host,
        "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
    ) || host
        .strip_suffix(".notify.windows.com")
        .is_some_and(|prefix| !prefix.is_empty())
}

fn validate_key(field: &'static str, value: &str, min: usize, max: usize) -> Result<(), ApiError> {
    let length = value.len();
    if !(min..=max).contains(&length)
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(invalid_subscription(format!(
            "{field} must be {min}-{max} base64url characters without padding"
        )));
    }
    Ok(())
}

fn normalize_user_agent(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_USER_AGENT_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_allowlist_accepts_only_known_push_services_over_https() {
        for endpoint in [
            "https://fcm.googleapis.com/fcm/send/abc123",
            "https://updates.push.services.mozilla.com/wpush/v2/token",
            "https://web.push.apple.com/abc123",
            "https://wns2-par02p.notify.windows.com/w/?token=abc",
            "https://a.b.notify.windows.com/path?token=1",
        ] {
            assert!(
                validate_endpoint(endpoint).is_ok(),
                "{endpoint} must be accepted"
            );
        }

        for endpoint in [
            "http://fcm.googleapis.com/fcm/send/abc123",
            "HTTPS://fcm.googleapis.com/fcm/send/abc123",
            "https://evil.example/fcm/send/abc",
            "https://evilfcm.googleapis.com/fcm/send/abc",
            "https://fcm.googleapis.com.evil.test/fcm/send/abc",
            "https://user:pass@fcm.googleapis.com/fcm/send/abc",
            "https://user@fcm.googleapis.com/fcm/send/abc",
            "https://fcm.googleapis.com:8443/fcm/send/abc",
            "https://127.0.0.1/fcm/send/abc",
            "https://10.0.0.5/fcm/send/abc",
            "https://[::1]/fcm/send/abc",
            "https://notify.windows.com/",
            "https://evilnotify.windows.com/path",
            "ftp://fcm.googleapis.com/fcm/send/abc",
            "",
            "https://",
        ] {
            assert!(
                validate_endpoint(endpoint).is_err(),
                "{endpoint} must be rejected"
            );
        }

        let too_long = format!("https://fcm.googleapis.com/{}", "a".repeat(2100));
        assert!(validate_endpoint(&too_long).is_err());
    }

    #[test]
    fn subscription_keys_require_base64url_without_padding_and_bounds() {
        assert!(validate_key("keys.p256dh", &"A".repeat(87), 16, 256).is_ok());
        assert!(validate_key("keys.auth", &"aB09-_".repeat(4), 8, 128).is_ok());

        for value in [
            String::new(),
            "A".repeat(15),
            "A".repeat(257),
            format!("{}=", "A".repeat(86)),
            format!("{}+", "A".repeat(86)),
            format!("{}/", "A".repeat(86)),
            "not base64url".to_string(),
        ] {
            assert!(
                validate_key("keys.p256dh", &value, 16, 256).is_err(),
                "{value:?} must be rejected"
            );
        }

        for value in [String::new(), "A".repeat(7), "A".repeat(129)] {
            assert!(validate_key("keys.auth", &value, 8, 128).is_err());
        }
    }

    #[test]
    fn user_agent_is_trimmed_and_bounded() {
        assert_eq!(normalize_user_agent(None), None);
        assert_eq!(normalize_user_agent(Some("  ")), None);
        assert_eq!(
            normalize_user_agent(Some("  Firefox/1  ")),
            Some("Firefox/1".to_string())
        );
        let long = "x".repeat(MAX_USER_AGENT_CHARS + 10);
        assert_eq!(
            normalize_user_agent(Some(&long)).unwrap().chars().count(),
            MAX_USER_AGENT_CHARS
        );
    }
}
