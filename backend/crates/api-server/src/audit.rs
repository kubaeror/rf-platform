//! Append-only admin audit trail.
//!
//! The admin router wraps its mutations with [`audit_admin_middleware`], which
//! records the authenticated actor, normalized action and target, outcome,
//! method/path detail, and source IP after the downstream response is
//! produced. Only non-sensitive metadata is persisted: request query strings,
//! bodies, headers, cookies, passwords, and tokens never enter the audit row.
//! Audit writes are best-effort and never replace or fail the API response.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::auth::rate_limit::client_ip;
use crate::models::CurrentUser;

/// Maximum length of `admin_audit_log.action` enforced by the database check.
const MAX_ACTION_CHARS: usize = 120;

/// The three allowed audit outcomes (`admin_audit_log_outcome_chk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    Success,
    Denied,
    Error,
}

impl AuditOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::Denied => "DENIED",
            Self::Error => "ERROR",
        }
    }

    /// Map an HTTP response status to the audit outcome.
    ///
    /// `2xx`/`3xx` responses are successes, `401`/`403` are authorization
    /// denials, and every other status (including validation errors and server
    /// failures) is recorded as an error.
    pub fn from_status(status: StatusCode) -> Self {
        match status.as_u16() {
            200..=399 => Self::Success,
            401 | 403 => Self::Denied,
            _ => Self::Error,
        }
    }
}

/// One row to append to `admin_audit_log`.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditRecord {
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub outcome: AuditOutcome,
    pub detail: Value,
    pub source_ip: Option<IpAddr>,
}

/// Append one audit row. A failed insert is logged without request data and
/// never fails the caller's response.
pub async fn record(pool: &PgPool, actor: &CurrentUser, record: &AuditRecord) {
    let source_ip = record.source_ip.map(|address| address.to_string());
    let result = sqlx::query(
        "INSERT INTO admin_audit_log
             (actor_user_id, actor_username, action, target_type, target_id,
              outcome, detail, source_ip)
         VALUES ($1, $2, $3, $4, $5, $6, $7, ($8::text)::inet)",
    )
    .bind(actor.id)
    .bind(&actor.username)
    .bind(&record.action)
    .bind(&record.target_type)
    .bind(record.target_id.as_deref())
    .bind(record.outcome.as_str())
    .bind(&record.detail)
    .bind(source_ip.as_deref())
    .execute(pool)
    .await;

    if let Err(error) = result {
        // Never log the record detail, query, or body: errors only need the
        // database failure to explain a missing audit row.
        tracing::error!(%error, "admin audit insert failed");
    }
}

/// Record state-changing admin requests after the handler or admin guard runs.
///
/// Mounted outside `require_admin` (and inside `require_auth`/`require_csrf`)
/// on the admin router so both successful mutations and `403` denials from
/// `require_admin` are captured with the authenticated actor. Requests without
/// a `CurrentUser` extension (unauthenticated `401`s) are left untouched and
/// not logged. `GET`/`HEAD`/`OPTIONS` requests are read-only and skipped.
pub async fn audit_admin_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    if !matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return next.run(request).await;
    }

    let Some(actor) = request.extensions().get::<CurrentUser>().cloned() else {
        return next.run(request).await;
    };

    let path = request.uri().path().to_string();
    let source_ip = client_ip(
        request.headers(),
        request.extensions().get::<ConnectInfo<SocketAddr>>(),
    );

    let response = next.run(request).await;
    let outcome = AuditOutcome::from_status(response.status());
    let audit = build_record(&method, &path, source_ip, outcome);
    record(&state.db, &actor, &audit).await;

    response
}

fn build_record(
    method: &Method,
    path: &str,
    source_ip: Option<IpAddr>,
    outcome: AuditOutcome,
) -> AuditRecord {
    AuditRecord {
        action: build_action(method, path),
        target_type: target_type(path),
        target_id: target_id(path),
        outcome,
        detail: build_detail(method, path),
        source_ip,
    }
}

fn build_action(method: &Method, path: &str) -> String {
    let mut action = format!("{} {}", method.as_str(), normalize_path(path));
    if action.chars().count() > MAX_ACTION_CHARS {
        action = action.chars().take(MAX_ACTION_CHARS).collect();
    }
    action
}

fn build_detail(method: &Method, path: &str) -> Value {
    json!({
        "method": method.as_str(),
        "path": path,
    })
}

/// Replace UUID, numeric, `uke:...`, and `cell:...` segments with `:id`.
///
/// Shared with the outer API request-log middleware so both logs use the same
/// segment rules; feed-token masking is layered on top by request_log.
pub(crate) fn normalize_path(path: &str) -> String {
    let mut normalized = String::with_capacity(path.len());
    for (index, segment) in path.split('/').enumerate() {
        if index > 0 {
            normalized.push('/');
        }
        if is_identifier_segment(segment) {
            normalized.push_str(":id");
        } else {
            normalized.push_str(segment);
        }
    }
    normalized
}

fn is_identifier_segment(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    if Uuid::parse_str(segment).is_ok() {
        return true;
    }
    if segment.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    segment
        .strip_prefix("uke:")
        .is_some_and(|rest| !rest.is_empty())
        || segment
            .strip_prefix("cell:")
            .is_some_and(|rest| !rest.is_empty())
}

fn target_type(path: &str) -> String {
    let rest = path.strip_prefix("/api/v1/admin/").unwrap_or("");
    let first = rest.split('/').next().unwrap_or("");
    if first.is_empty() {
        "admin".to_string()
    } else {
        first.to_string()
    }
}

fn target_id(path: &str) -> Option<String> {
    path.rsplit('/')
        .find(|segment| !segment.is_empty())
        .filter(|segment| is_identifier_segment(segment))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;

    use super::*;

    fn source_ip(value: &str) -> Option<IpAddr> {
        Some(value.parse().expect("valid ip"))
    }

    #[test]
    fn normalizes_identifier_segments_to_id_placeholder() {
        assert_eq!(
            normalize_path("/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000"),
            "/api/v1/admin/users/:id"
        );
        assert_eq!(
            normalize_path("/api/v1/admin/bts/overrides/42"),
            "/api/v1/admin/bts/overrides/:id"
        );
        assert_eq!(
            normalize_path("/api/v1/admin/bts/overrides/uke:0123456789abcdef"),
            "/api/v1/admin/bts/overrides/:id"
        );
        assert_eq!(
            normalize_path("/api/v1/admin/bts/overrides/cell:700"),
            "/api/v1/admin/bts/overrides/:id"
        );
        assert_eq!(
            normalize_path("/api/v1/admin/sources/RRL"),
            "/api/v1/admin/sources/RRL"
        );
        assert_eq!(
            normalize_path("/api/v1/admin/manual-imports/12/retry"),
            "/api/v1/admin/manual-imports/:id/retry"
        );
    }

    #[test]
    fn builds_method_and_normalized_path_action() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        assert_eq!(
            build_action(&Method::PATCH, &format!("/api/v1/admin/users/{uuid}")),
            "PATCH /api/v1/admin/users/:id"
        );
        assert_eq!(
            build_action(&Method::POST, "/api/v1/admin/users"),
            "POST /api/v1/admin/users"
        );
        assert_eq!(
            build_action(&Method::DELETE, "/api/v1/admin/web-sdrs/7"),
            "DELETE /api/v1/admin/web-sdrs/:id"
        );
    }

    #[test]
    fn truncates_actions_to_the_database_limit() {
        let path = format!("/api/v1/admin/{}", "a".repeat(200));
        let action = build_action(&Method::POST, &path);
        assert_eq!(action.chars().count(), MAX_ACTION_CHARS);
        assert!(action.starts_with("POST /api/v1/admin/"));
    }

    #[test]
    fn extracts_target_type_and_identifier_target_id() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        assert_eq!(target_type("/api/v1/admin/users"), "users");
        assert_eq!(target_type("/api/v1/admin/sources/RRL"), "sources");
        assert_eq!(
            target_type("/api/v1/admin/manual-imports/12/retry"),
            "manual-imports"
        );
        assert_eq!(target_type("/api/v1/admin/web-sdrs/7"), "web-sdrs");
        assert_eq!(target_type("/api/v1/admin/bts/overrides/42"), "bts");
        assert_eq!(target_type("/api/v1/admin"), "admin");

        assert_eq!(
            target_id(&format!("/api/v1/admin/users/{uuid}")),
            Some(uuid.to_string())
        );
        assert_eq!(
            target_id("/api/v1/admin/bts/overrides/42"),
            Some("42".to_string())
        );
        assert_eq!(
            target_id("/api/v1/admin/bts/overrides/uke:0123456789abcdef"),
            Some("uke:0123456789abcdef".to_string())
        );
        assert_eq!(
            target_id("/api/v1/admin/bts/overrides/cell:700"),
            Some("cell:700".to_string())
        );
        assert_eq!(target_id("/api/v1/admin/sources/RRL"), None);
        assert_eq!(target_id("/api/v1/admin/manual-imports/12/retry"), None);
        assert_eq!(target_id("/api/v1/admin/users"), None);
    }

    #[test]
    fn detail_contains_only_method_and_path() {
        let detail = build_detail(&Method::POST, "/api/v1/admin/users");
        assert_eq!(
            detail,
            json!({"method": "POST", "path": "/api/v1/admin/users"})
        );
        let object = detail.as_object().expect("detail object");
        assert_eq!(object.len(), 2);
        assert!(object.contains_key("method"));
        assert!(object.contains_key("path"));
        let serialized = detail.to_string();
        for forbidden in ["password", "cookie", "token", "authorization", "?secret"] {
            assert!(
                !serialized.to_lowercase().contains(forbidden),
                "detail must not contain {forbidden}: {serialized}"
            );
        }
    }

    #[test]
    fn build_record_combines_all_fields() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let record = build_record(
            &Method::PATCH,
            &format!("/api/v1/admin/users/{uuid}"),
            source_ip("203.0.113.7"),
            AuditOutcome::Success,
        );

        assert_eq!(record.action, "PATCH /api/v1/admin/users/:id");
        assert_eq!(record.target_type, "users");
        assert_eq!(record.target_id, Some(uuid.to_string()));
        assert_eq!(record.outcome, AuditOutcome::Success);
        assert_eq!(
            record.detail,
            json!({
                "method": "PATCH",
                "path": format!("/api/v1/admin/users/{uuid}"),
            })
        );
        assert_eq!(record.source_ip, source_ip("203.0.113.7"));
    }

    #[test]
    fn maps_statuses_to_outcomes() {
        for status in [200, 201, 204, 301, 302, 304, 399] {
            assert_eq!(
                AuditOutcome::from_status(StatusCode::from_u16(status).unwrap()),
                AuditOutcome::Success,
                "{status}"
            );
        }
        for status in [401, 403] {
            assert_eq!(
                AuditOutcome::from_status(StatusCode::from_u16(status).unwrap()),
                AuditOutcome::Denied,
                "{status}"
            );
        }
        for status in [400, 404, 409, 422, 500, 503] {
            assert_eq!(
                AuditOutcome::from_status(StatusCode::from_u16(status).unwrap()),
                AuditOutcome::Error,
                "{status}"
            );
        }
        assert_eq!(AuditOutcome::Success.as_str(), "SUCCESS");
        assert_eq!(AuditOutcome::Denied.as_str(), "DENIED");
        assert_eq!(AuditOutcome::Error.as_str(), "ERROR");
    }

    #[test]
    fn client_ip_helper_supports_xff_and_missing_connect_info() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            axum::http::HeaderValue::from_static("198.51.100.10, 203.0.113.7"),
        );
        assert_eq!(client_ip(&headers, None), source_ip("203.0.113.7"));
        assert_eq!(client_ip(&HeaderMap::new(), None), None);
    }
}
