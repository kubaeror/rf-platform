//! RF propagation and analysis engine.
//!
//! The crate is pure: it performs no I/O beyond in-memory formatting. Callers
//! supply coordinates from `core_models` and distances derived from
//! `core_models::geo`, keeping the propagation math independent of storage.

pub mod chirp;
pub mod propagation;
pub mod satellite_pass;
