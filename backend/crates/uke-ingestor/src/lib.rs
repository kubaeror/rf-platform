//! UKE ingestor library.
//!
//! The binary in `src/main.rs` is a thin wrapper around the modules exposed
//! here. Later tasks add the database, pipeline, and parser modules.

pub mod archive;
pub mod bip;
pub mod cli;
pub mod common;
pub mod config;
pub mod dane;
pub mod db;
pub mod drafts;
pub mod error;
pub mod geocode;
pub mod http;
pub mod pdf;
pub mod pipeline;
pub mod s3;
pub mod sources;

pub use archive::{RawArchive, RawFile, sha256_hex};
pub use bip::{PlkClient, UkeBipClient};
pub use cli::{Cli, Command, RunArgs};
pub use common::{Cell, CsvTable, XlsxTable};
pub use config::Config;
pub use dane::{DaneClient, Snapshot};
pub use error::{IngestError, Result};
pub use geocode::{CityCentroidMeta, CityGeocoder, normalize_city};
pub use http::HttpClient;
pub use pipeline::{IngestContext, RunOptions, SourceReport};
pub use s3::RawStore;
pub use sources::Source;
