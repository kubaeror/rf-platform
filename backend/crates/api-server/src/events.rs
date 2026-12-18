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
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::models::AlertNotification;

/// PostgreSQL notification channel shared by the trigger and the listener.
pub const ALERT_EVENTS_CHANNEL: &str = "rf_alert_events";

/// Default number of notifications buffered per SSE subscriber.
pub const EVENT_HUB_CAPACITY: usize = 256;

const INITIAL_RECONNECT_BACKOFF: Duration = Duration::from_secs(1);
const MAX_RECONNECT_BACKOFF: Duration = Duration::from_secs(30);

/// In-process broadcast hub shared by the listener and SSE handlers.
#[derive(Clone)]
pub struct EventHub {
    tx: broadcast::Sender<AlertNotification>,
}

impl EventHub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(1));
        Self { tx }
    }

    /// Publish an alert to all current subscribers. A missing subscriber is
    /// not an error; the database outbox remains the durable record.
    pub fn publish(&self, notification: AlertNotification) {
        let _ = self.tx.send(notification);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AlertNotification> {
        self.tx.subscribe()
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
/// 1 s up to 30 s. The database URL is parsed once without logging it; errors
/// identify only the channel/state, never the DSN or notification payload.
pub fn spawn_alert_listener(database_url: impl Into<String>, hub: EventHub) -> JoinHandle<()> {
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

        listen_loop(options, hub).await;
    })
}

async fn listen_loop(options: PgConnectOptions, hub: EventHub) {
    let mut backoff = INITIAL_RECONNECT_BACKOFF;

    loop {
        match connect_listener(&options).await {
            Ok(mut listener) => {
                tracing::info!(
                    channel = ALERT_EVENTS_CHANNEL,
                    "alert event listener connected"
                );
                backoff = INITIAL_RECONNECT_BACKOFF;

                loop {
                    match listener.recv().await {
                        Ok(notification) => {
                            match serde_json::from_str::<AlertNotification>(notification.payload())
                            {
                                Ok(event) => {
                                    tracing::debug!(
                                        id = %event.id,
                                        event_type = %event.event_type,
                                        "received alert event"
                                    );
                                    hub.publish(event);
                                }
                                Err(error) => {
                                    tracing::warn!(
                                        %error,
                                        channel = notification.channel(),
                                        "ignoring malformed alert event notification"
                                    );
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
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    channel = ALERT_EVENTS_CHANNEL,
                    "alert event listener connection failed; retrying"
                );
            }
        }

        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_RECONNECT_BACKOFF);
    }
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
