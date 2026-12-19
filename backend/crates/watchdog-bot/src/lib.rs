//! Watchdog matching, delivery, health monitoring, and retention for the RF
//! platform.
//!
//! The matcher reads new rows from the regulatory and live history streams,
//! evaluates each event against the active watchdogs, and writes matched
//! alerts to the `alert_events` outbox. The dispatcher delivers those alerts
//! through Discord and Telegram with retries. The health loop probes the API
//! and worker heartbeats and alerts an admin channel on transitions, while the
//! daily maintenance pass prunes the alert outbox.

pub mod cli;
pub mod config;
pub mod db;
pub mod delivery;
pub mod digest;
pub mod dispatcher;
pub mod health;
pub mod maintenance;
pub mod matcher;
pub mod pass_reminders;
pub mod schedule;
pub mod webpush;

pub use cli::{Cli, Command, RunArgs};
pub use config::Config;
pub use db::run_matcher;
pub use delivery::{
    AlertEventRow, DeliveryOutcome, DeliveryTarget, deliver, deliver_digest, target_from_watchdog,
};
pub use digest::{build_digest_message, run_digest, run_digest_with_shutdown};
pub use dispatcher::{
    delivery_client, run_dispatcher, run_dispatcher_with_shutdown, run_dispatcher_with_shutdown_at,
};
pub use health::{HealthState, run_health, should_alert, worker_is_healthy};
pub use maintenance::run_maintenance;
pub use matcher::{AlertCandidate, EventKind, GeoPoint, WatchdogRow, matches};
pub use pass_reminders::{
    reminder_body_and_payload, reminder_title, run_pass_reminders,
    run_pass_reminders_with_shutdown, upcoming_reminder_passes,
};
pub use schedule::{digest_due, is_quiet, local_minute, next_quiet_end};
pub use webpush::{
    PushOutcome, PushSender, PushSubscription, WebPushPayload, WebPushSender, build_alert_payload,
    build_digest_payload, deliver_webpush, serialize_payload, validate_endpoint_allowlist,
};
