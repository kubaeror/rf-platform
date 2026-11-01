//! Watchdog matching and delivery for the RF platform.
//!
//! The matcher reads new rows from the regulatory and live history streams,
//! evaluates each event against the active watchdogs, and writes matched
//! alerts to the `alert_events` outbox. Delivery and health loops land in
//! later tasks; this crate currently provides the configuration, CLI, event
//! mapping, matching, and outbox insertion foundation.

pub mod cli;
pub mod config;
pub mod db;
pub mod matcher;

pub use cli::{Cli, Command, RunArgs};
pub use config::Config;
pub use db::run_matcher;
pub use matcher::{AlertCandidate, EventKind, GeoPoint, WatchdogRow, matches};
