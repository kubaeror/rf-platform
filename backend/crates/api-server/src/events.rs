//! Real-time alert fan-out from PostgreSQL `LISTEN/NOTIFY` to SSE clients.
//!
//! The API process owns one background `PgListener` per instance. Migration
//! 0051 publishes the small public alert envelope on the `rf_alert_events`
//! channel whenever an `alert_events` row is inserted or its `status` changes.
//! The listener parses that JSON into [`AlertNotification`] and publishes it
//! into the in-process [`EventHub`], where each authenticated SSE stream
//! filters to its own user before serializing.
//!
//! Alert titles may contain station names, so logs only identify an event by
//! its id and event type; notification payloads are never logged.

use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

use crate::models::AlertNotification;

/// PostgreSQL notification channel shared by the trigger and the listener.
pub const ALERT_EVENTS_CHANNEL: &str = "rf_alert_events";

/// Default number of notifications buffered per SSE subscriber.
pub const EVENT_HUB_CAPACITY: usize = 256;

const INITIAL_RECONNECT_BACKOFF: Duration = Duration::from_secs(1);
const MAX_RECONNECT_BACKOFF: Duration = Duration::from_secs(30);
/// A connection that stayed healthy this long resets the reconnect backoff
/// even if no notification arrived.
const STABLE_CONNECTION: Duration = Duration::from_secs(30);

/// In-process broadcast hub shared by the listener and SSE handlers.
#[derive(Clone)]
pub struct EventHub {
    tx: broadcast::Sender<AlertNotification>,
    shutdown_tx: watch::Sender<bool>,
}

impl EventHub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(1));
        // `send_replace` always updates the watch value, even when no SSE
        // stream is currently subscribed.
        let (shutdown_tx, _) = watch::channel(false);
        Self { tx, shutdown_tx }
    }

    /// Publish an alert to all current subscribers. A missing subscriber is
    /// not an error; the database outbox remains the durable record.
    pub fn publish(&self, notification: AlertNotification) {
        let _ = self.tx.send(notification);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AlertNotification> {
        self.tx.subscribe()
    }

    /// Signal every open SSE stream to finish and prevent new streams from
    /// staying open. Idempotent; subscribers observe the current state.
    pub fn shutdown(&self) {
        self.shutdown_tx.send_replace(true);
    }

    /// Whether [`EventHub::shutdown`] has been called.
    pub fn is_shutdown(&self) -> bool {
        *self.shutdown_tx.borrow()
    }

    /// Watch sender state for streams that need to end on shutdown.
    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_tx.subscribe()
    }
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new(EVENT_HUB_CAPACITY)
    }
}

impl std::fmt::Debug for EventHub {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EventHub")
            .field("receivers", &self.tx.receiver_count())
            .finish()
    }
}

/// Start the process-lifetime PostgreSQL listener task.
///
/// Connection and receive failures are retried with exponential backoff from
/// 1 s up to 30 s. The backoff is reset only after a notification was actually
/// received or the connection stayed healthy for [`STABLE_CONNECTION`], never
/// immediately after connect, so a connection that flaps is not retried at 1 s
/// forever. The database URL is parsed once without logging it; errors identify
/// only the channel/state, never the DSN or notification payload.
pub fn spawn_alert_listener(database_url: impl Into<String>, hub: EventHub) -> JoinHandle<()> {
    spawn_alert_listener_with_ready(database_url, hub, None)
}

/// Test seam: like [`spawn_alert_listener`], optionally signalling once the
/// first `LISTEN` has been established through a oneshot sender.
pub fn spawn_alert_listener_with_ready(
    database_url: impl Into<String>,
    hub: EventHub,
    ready: Option<tokio::sync::oneshot::Sender<()>>,
) -> JoinHandle<()> {
    let database_url = database_url.into();
    tokio::spawn(async move {
        let options = match database_url.parse::<PgConnectOptions>() {
            Ok(options) => options,
            Err(_) => {
                tracing::error!(
                    channel = ALERT_EVENTS_CHANNEL,
                    "alert event listener has an invalid database URL; SSE alerts are disabled"
                );
                return;
            }
        };

        listen_loop(options, hub, ready).await;
    })
}

async fn listen_loop(
    options: PgConnectOptions,
    hub: EventHub,
    mut ready: Option<tokio::sync::oneshot::Sender<()>>,
) {
    let mut backoff = INITIAL_RECONNECT_BACKOFF;

    loop {
        let mut stable = false;
        match connect_listener(&options).await {
            Ok(mut listener) => {
                tracing::info!(
                    channel = ALERT_EVENTS_CHANNEL,
                    "alert event listener connected"
                );
                if let Some(ready) = ready.take() {
                    let _ = ready.send(());
                }
                let connected_at = tokio::time::Instant::now();

                loop {
                    match listener.recv().await {
                        Ok(notification) => {
                            // A delivered notification proves the connection is
                            // healthy; allow the next reconnect to start at 1 s.
                            stable = true;
                            match parse_alert_notification(notification.payload()) {
                                Ok(event) => {
                                    tracing::debug!(
                                        id = %event.id,
                                        event_type = %event.event_type,
                                        "received alert event"
                                    );
                                    hub.publish(event);
                                }
                                Err(error) => {
                                    log_malformed_notification(&error, notification.channel());
                                }
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                %error,
                                channel = ALERT_EVENTS_CHANNEL,
                                "alert event listener disconnected; reconnecting"
                            );
                            break;
                        }
                    }
                }
                if connected_at.elapsed() >= STABLE_CONNECTION {
                    stable = true;
                }
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    channel = ALERT_EVENTS_CHANNEL,
                    "alert event listener connection failed; retrying"
                );
            }
        }

        let (delay, next) = reconnect_delay_and_next(backoff, stable);
        backoff = next;
        tokio::time::sleep(delay).await;
    }
}

/// Next reconnect delay and the backoff value to remember for the attempt
/// after it. A stable connection resets the delay to the 1 s floor; an unstable
/// one continues the exponential growth up to [`MAX_RECONNECT_BACKOFF`].
fn reconnect_delay_and_next(current: Duration, stable: bool) -> (Duration, Duration) {
    let delay = if stable {
        INITIAL_RECONNECT_BACKOFF
    } else {
        current.min(MAX_RECONNECT_BACKOFF)
    };
    (delay, (delay * 2).min(MAX_RECONNECT_BACKOFF))
}

fn parse_alert_notification(payload: &str) -> Result<AlertNotification, serde_json::Error> {
    serde_json::from_str(payload)
}

/// Log only the sanitized error class/position; never the payload or the
/// serde message, which may echo a string value from malformed JSON.
fn log_malformed_notification(error: &serde_json::Error, channel: &str) {
    tracing::warn!(
        category = ?error.classify(),
        line = error.line(),
        column = error.column(),
        channel,
        "ignoring malformed alert event notification"
    );
}

async fn connect_listener(options: &PgConnectOptions) -> Result<PgListener, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options.clone())
        .await?;
    let mut listener = PgListener::connect_with(&pool).await?;
    listener.listen(ALERT_EVENTS_CHANNEL).await?;
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_backoff_grows_for_flapping_connections_and_resets_when_stable() {
        let (delay, next) = reconnect_delay_and_next(INITIAL_RECONNECT_BACKOFF, false);
        assert_eq!(delay, Duration::from_secs(1));
        assert_eq!(next, Duration::from_secs(2));
        let (delay, next) = reconnect_delay_and_next(next, false);
        assert_eq!(delay, Duration::from_secs(2));
        assert_eq!(next, Duration::from_secs(4));
        let (delay, next) = reconnect_delay_and_next(MAX_RECONNECT_BACKOFF, false);
        assert_eq!(delay, MAX_RECONNECT_BACKOFF);
        assert_eq!(next, MAX_RECONNECT_BACKOFF);
        let (delay, next) = reconnect_delay_and_next(next, true);
        assert_eq!(delay, INITIAL_RECONNECT_BACKOFF);
        assert_eq!(next, Duration::from_secs(2));
    }

    #[test]
    fn malformed_notification_error_keeps_only_safe_location_fields() {
        let secret = "SECRET_PAYLOAD_TITLE";
        let error = parse_alert_notification(&format!("{{\"id\": \"{secret}\", \"user_id\": 7}}"))
            .expect_err("malformed notification");
        assert!(error.line() >= 1);
        assert!(error.column() >= 1);
        let rendered = format!("{:?}", error.classify());
        assert!(rendered.len() < 32, "{rendered}");
    }
}
