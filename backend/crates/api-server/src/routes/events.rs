//! Server-Sent Events stream of per-user watchdog alerts.
//!
//! The route is mounted in the protected router, so authentication and the
//! same-origin session cookie are enforced before the stream opens. Events are
//! filtered by `user_id` in memory and serialized as [`AlertStreamEvent`],
//! which never includes `user_id`, the alert body/payload, dedupe keys, or
//! watchdog endpoints.

use std::convert::Infallible;
use std::time::Duration;

use axum::Extension;
use axum::Router;
use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use uuid::Uuid;

use crate::AppState;
use crate::models::{AlertNotification, AlertStreamEvent, CurrentUser};

const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(15);

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/events/stream", get(stream_events))
}

/// Open the authenticated SSE alert stream for the current user.
pub async fn stream_events(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    let receiver = state.events.subscribe();

    let ready = tokio_stream::once(Ok::<Event, Infallible>(
        Event::default().event("ready").data("{\"connected\":true}"),
    ));

    let alerts = BroadcastStream::new(receiver)
        .map_while(move |item| match item {
            Ok(notification) => Some(
                public_alert_event(notification, user.id)
                    .map(|event| Ok::<Event, Infallible>(alert_sse_event(event))),
            ),
            Err(BroadcastStreamRecvError::Lagged(_)) => {
                Some(Some(Ok(Event::default().event("lagged").data("{}"))))
            }
        })
        .filter_map(|item| item);

    let stream = ready.chain(alerts);

    let mut headers = HeaderMap::new();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );

    (
        headers,
        Sse::new(stream).keep_alive(
            KeepAlive::new()
                .interval(KEEP_ALIVE_INTERVAL)
                .text("keep-alive"),
        ),
    )
        .into_response()
}

/// Convert an [`AlertNotification`] into its public SSE shape, dropping events
/// owned by a different user.
pub fn public_alert_event(
    notification: AlertNotification,
    user_id: Uuid,
) -> Option<AlertStreamEvent> {
    if notification.user_id != user_id {
        return None;
    }

    Some(AlertStreamEvent {
        id: notification.id,
        watchdog_id: notification.watchdog_id,
        event_type: notification.event_type,
        entity_type: notification.entity_type,
        entity_id: notification.entity_id,
        status: notification.status,
        title: notification.title,
        created_at: notification.created_at,
    })
}

fn alert_sse_event(event: AlertStreamEvent) -> Event {
    let data = serde_json::to_string(&event).expect("alert stream event is serializable");
    Event::default().event("alert").data(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    fn notification(user_id: Uuid) -> AlertNotification {
        AlertNotification {
            id: Uuid::new_v4(),
            user_id,
            watchdog_id: Uuid::new_v4(),
            event_type: "STATION_NEW".to_string(),
            entity_type: "STATION".to_string(),
            entity_id: Uuid::new_v4().to_string(),
            status: "PENDING".to_string(),
            title: "Nowa stacja: TEST".to_string(),
            created_at: DateTime::parse_from_rfc3339("2026-12-18T01:02:03.123456+00:00")
                .expect("valid timestamp")
                .with_timezone(&Utc),
        }
    }

    #[test]
    fn public_alert_event_filters_other_users() {
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let alert = notification(owner);

        assert!(
            public_alert_event(alert.clone(), other).is_none(),
            "alerts must never cross user streams"
        );

        let public = public_alert_event(alert.clone(), owner).expect("owner receives the alert");
        assert_eq!(public.id, alert.id);
        assert_eq!(public.watchdog_id, alert.watchdog_id);
        assert_eq!(public.event_type, alert.event_type);
        assert_eq!(public.entity_type, alert.entity_type);
        assert_eq!(public.entity_id, alert.entity_id);
        assert_eq!(public.status, alert.status);
        assert_eq!(public.title, alert.title);
        assert_eq!(public.created_at, alert.created_at);
    }

    #[test]
    fn public_alert_event_serializes_without_private_fields() {
        let owner = Uuid::new_v4();
        let public = public_alert_event(notification(owner), owner).expect("owner event");
        let serialized = serde_json::to_string(&public).expect("serialize alert");
        let value: serde_json::Value = serde_json::from_str(&serialized).expect("valid json");
        let object = value.as_object().expect("alert event is an object");

        assert!(!object.contains_key("user_id"));
        assert!(!object.contains_key("endpoint"));
        assert!(!object.contains_key("target_endpoint"));
        assert!(!object.contains_key("payload"));
        assert!(!object.contains_key("body"));
        assert!(!object.contains_key("dedupe_key"));
        assert_eq!(object.len(), 8);
        assert!(!serialized.contains(&owner.to_string()));
    }
}
