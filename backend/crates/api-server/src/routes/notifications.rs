//! Notification center API for the authenticated user.
//!
//! Mounted under the protected router, so every route requires a session and
//! POST mutations require the CSRF header. Queries are owner-scoped: another
//! user's notification id is a 404 and never reveals whether it exists.
//! Responses include the notification projection only (never internal payload,
//! dedupe key, delivery attempts, or watchdog endpoints) and are `no-store`.

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use uuid::Uuid;

use crate::AppState;
use crate::db::notifications::{self, NotificationFilter};
use crate::error::ApiError;
use crate::models::{
    CurrentUser, MarkAllReadResponse, NotificationListQuery, NotificationSummary, Page,
    UnreadCountResponse,
};
use crate::routes::{normalize, pagination};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/notifications", get(list_notifications))
        .route("/api/v1/notifications/unread-count", get(unread_count))
        .route("/api/v1/notifications/read-all", post(mark_all_read))
        .route("/api/v1/notifications/{id}/read", post(mark_read))
        .route(
            "/api/v1/notifications/{id}/dismiss",
            post(dismiss_notification),
        )
}

fn parse_filter(status: Option<String>) -> Result<NotificationFilter, ApiError> {
    let value = normalize(status);
    match value.as_deref() {
        None | Some("unread") => Ok(NotificationFilter::Unread),
        Some("all") => Ok(NotificationFilter::All),
        Some("dismissed") => Ok(NotificationFilter::Dismissed),
        Some(_) => Err(ApiError::bad_request_with_code(
            "invalid_notification_status",
            "status must be one of unread, all, dismissed",
        )),
    }
}

/// List the current user's notifications. Defaults to the `unread` view;
/// `all` includes unread and read rows but never dismissed ones, and
/// `dismissed` shows only dismissed rows.
pub async fn list_notifications(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<NotificationListQuery>,
) -> Result<Json<Page<NotificationSummary>>, ApiError> {
    let filter = parse_filter(query.status)?;
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        notifications::list_notifications(&state.db, user.id, filter, page).await?,
    ))
}

/// Count unread, non-dismissed notifications owned by the current user.
pub async fn unread_count(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<UnreadCountResponse>, ApiError> {
    let unread = notifications::unread_count(&state.db, user.id).await?;
    Ok(Json(UnreadCountResponse { unread }))
}

/// Mark one owned notification as read (idempotent); 404 for foreign/missing.
pub async fn mark_read(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<NotificationSummary>, ApiError> {
    let updated = notifications::mark_read(&state.db, user.id, id)
        .await?
        .ok_or_else(notification_not_found)?;
    Ok(Json(updated))
}

/// Mark all owned unread, non-dismissed notifications as read.
pub async fn mark_all_read(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<MarkAllReadResponse>, ApiError> {
    let updated = notifications::mark_all_read(&state.db, user.id).await?;
    Ok(Json(MarkAllReadResponse { updated }))
}

/// Dismiss one owned notification (idempotent; also sets read_at); 404 for
/// foreign/missing.
pub async fn dismiss_notification(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<NotificationSummary>, ApiError> {
    let updated = notifications::dismiss(&state.db, user.id, id)
        .await?
        .ok_or_else(notification_not_found)?;
    Ok(Json(updated))
}

fn notification_not_found() -> ApiError {
    ApiError::not_found_with_code("notification_not_found", "notification not found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_status_filter_defaults_to_unread_and_rejects_unknown() {
        assert_eq!(
            parse_filter(None).expect("default"),
            NotificationFilter::Unread
        );
        assert_eq!(
            parse_filter(Some("  ".to_string())).expect("blank"),
            NotificationFilter::Unread
        );
        assert_eq!(
            parse_filter(Some("unread".to_string())).expect("unread"),
            NotificationFilter::Unread
        );
        assert_eq!(
            parse_filter(Some(" all ".to_string())).expect("all"),
            NotificationFilter::All
        );
        assert_eq!(
            parse_filter(Some("dismissed".to_string())).expect("dismissed"),
            NotificationFilter::Dismissed
        );

        for invalid in ["UNREAD", "read", "unknown", "dismissed,unread"] {
            let error = parse_filter(Some(invalid.to_string())).expect_err(invalid);
            assert_eq!(
                error.to_string(),
                "status must be one of unread, all, dismissed"
            );
        }
    }
}
