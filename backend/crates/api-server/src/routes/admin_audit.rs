//! Read-only admin audit log endpoint.
//!
//! Mounted under the admin router, so `GET /api/v1/admin/audit` requires an
//! authenticated admin session. Reads are not audited themselves (only
//! state-changing methods are recorded). Responses are JSON with the standard
//! `no-store` cache header from the global middleware.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::{DateTime, Utc};

use crate::AppState;
use crate::db::admin_audit::{self, AdminAuditFilters};
use crate::error::ApiError;
use crate::models::{AdminAuditEntry, AdminAuditQuery, Page};
use crate::routes::{normalize, pagination};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/admin/audit", get(list_audit))
}

/// List audit entries newest first with action/actor/time filters and
/// pagination.
pub async fn list_audit(
    State(state): State<AppState>,
    Query(query): Query<AdminAuditQuery>,
) -> Result<Json<Page<AdminAuditEntry>>, ApiError> {
    let from = parse_timestamp(query.from, "from")?;
    let to = parse_timestamp(query.to, "to")?;
    if let (Some(from), Some(to)) = (from, to)
        && from > to
    {
        return Err(ApiError::bad_request("from must be on or before to"));
    }

    let page = pagination(query.limit, query.offset);
    let filters = AdminAuditFilters {
        action: normalize(query.action),
        actor: normalize(query.actor),
        from,
        to,
    };

    Ok(Json(
        admin_audit::list_entries(&state.db, &filters, page.limit, page.offset).await?,
    ))
}

fn parse_timestamp(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<DateTime<Utc>>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };

    DateTime::parse_from_rfc3339(&raw)
        .map(|timestamp| Some(timestamp.with_timezone(&Utc)))
        .map_err(|_| ApiError::bad_request(format!("{field} must be an RFC3339 timestamp")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339_timestamps_and_blank_as_absent() {
        assert_eq!(parse_timestamp(None, "from").expect("absent"), None);
        assert_eq!(
            parse_timestamp(Some("  ".to_string()), "from").expect("blank"),
            None
        );
        let parsed = parse_timestamp(Some("2026-01-02T01:00:00+01:00".to_string()), "from")
            .expect("valid timestamp");
        assert_eq!(
            parsed,
            Some(
                DateTime::parse_from_rfc3339("2026-01-02T00:00:00Z")
                    .expect("reference")
                    .with_timezone(&Utc)
            )
        );
        assert!(parse_timestamp(Some("2026-01-02".to_string()), "to").is_err());
    }
}
