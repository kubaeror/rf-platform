//! Watchdog matching and delivery for the RF platform.
//!
//! The matcher reads new rows from the regulatory and live history streams,
//! evaluates each event against the active watchdogs, and writes matched
//! alerts to the `alert_events` outbox. The dispatcher delivers those alerts
//! through Discord and Telegram with retries. The health loop lands in a later
//! task; this crate currently provides configuration, CLI, event mapping,
//! matching, outbox insertion, delivery, and dispatch.

pub mod cli;
pub mod config;
pub mod db;
pub mod delivery;
pub mod dispatcher;
pub mod matcher;

pub use cli::{Cli, Command, RunArgs};
pub use config::Config;
pub use db::run_matcher;
pub use delivery::{AlertEventRow, DeliveryOutcome, DeliveryTarget, deliver, target_from_watchdog};
pub use dispatcher::{run_dispatcher, run_dispatcher_with_shutdown};
pub use matcher::{AlertCandidate, EventKind, GeoPoint, WatchdogRow, matches};
