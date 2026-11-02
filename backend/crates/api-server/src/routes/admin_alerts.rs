//! Admin alert-outbox reads.
//!
//! The route is mounted under the shared admin router, so `require_admin`
//! rejects every non-admin caller. Only outbox fields needed by the delivery
//! table are selected; `payload`, `dedupe_key`, and watchdog endpoints are
//! never returned.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::stations::Pagination;
use crate::db::watchdogs;
use crate::error::ApiError;
use crate::models::{AlertEventSummary, ListAlertEventsQuery, Page};

/// Statuses allowed by the `alert_events_status_chk` constraint.
const ALERT_STATUSES: [&str; 4] = ["PENDING", "SENT", "FAILED", "SKIPPED"];
const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/admin/alert-events", get(list_alert_events))
}

pub async fn list_alert_events(
    State(state): State<AppState>,
    Query(query): Query<ListAlertEventsQuery>,
) -> Result<Json<Page<AlertEventSummary>>, ApiError> {
    let limit = i64::from(query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT));
    let offset = i64::from(query.offset.unwrap_or(0));
    let status = query
        .status
        .map(|status| status.trim().to_ascii_uppercase())
        .filter(|status| !status.is_empty());

    if let Some(status) = status.as_deref()
        && !ALERT_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(
            "status must be one of PENDING, SENT, FAILED, SKIPPED",
        ));
    }

    let page = Pagination { limit, offset };

    Ok(Json(
        watchdogs::list_all_alert_events(&state.db, status.as_deref(), page).await?,
    ))
}
