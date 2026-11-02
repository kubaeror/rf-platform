//! Live source workers for the RF platform.
//!
//! The binary in `src/main.rs` is a thin wrapper around the modules exposed
//! here. Source-specific parsers and writers land in later tasks; this crate
//! provides the shared configuration, context, heartbeat, locking, and
//! retention foundation.

pub mod cli;
pub mod config;
pub mod context;
pub mod db;
pub mod heartbeat;
pub mod receiver_check;
pub mod redact;
pub mod sources;
pub mod url_guard;

pub use cli::{Cli, Command, RunArgs, SeedWebsdrArgs, SourceSelection};
pub use config::{Bbox, Config};
pub use context::WorkerContext;
pub use db::{GeoPoint, RepeaterDraft, repeater_row_hash, upsert_repeaters};
pub use heartbeat::{HeartbeatStatus, run_locked, run_maintenance, upsert_heartbeat};
pub use sources::{SourceKind, run_source};

/// Counts produced by one source run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    /// Rows returned by the source or observed in the database.
    pub seen: i64,
    /// Rows inserted or meaningfully changed.
    pub changed: i64,
}
