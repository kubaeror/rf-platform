//! UKE ingestor library.
//!
//! The binary in `src/main.rs` is a thin wrapper around the modules exposed
//! here. Later tasks add the network, database, pipeline, and parser modules.

pub mod cli;
pub mod config;
pub mod error;
pub mod sources;

pub use cli::{Cli, Command, RunArgs};
pub use config::Config;
pub use error::{IngestError, Result};
pub use sources::Source;
