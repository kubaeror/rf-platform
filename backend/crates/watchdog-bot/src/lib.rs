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
pub mod dispatcher;
pub mod health;
pub mod maintenance;
pub mod matcher;

pub use cli::{Cli, Command, RunArgs};
pub use config::Config;
pub use db::run_matcher;
pub use delivery::{AlertEventRow, DeliveryOutcome, DeliveryTarget, deliver, target_from_watchdog};
pub use dispatcher::{delivery_client, run_dispatcher, run_dispatcher_with_shutdown};
pub use health::{HealthState, run_health, should_alert, worker_is_healthy};
pub use maintenance::run_maintenance;
pub use matcher::{AlertCandidate, EventKind, GeoPoint, WatchdogRow, matches};
