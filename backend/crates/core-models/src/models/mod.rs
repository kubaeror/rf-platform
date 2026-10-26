//! Domain models staged for ingestion.

pub mod network_site;
pub mod registry;
pub mod source;
pub mod station;

pub use network_site::NetworkSiteDraft;
pub use registry::RegistryEntryDraft;
pub use source::SourceDraft;
pub use station::{ChannelDraft, StationDraft};
