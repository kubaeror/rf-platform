//! Core domain models, parsers, keys, and dedup helpers for the RF platform.
//!
//! This crate is pure: it performs no I/O and has no database or network
//! dependencies.

pub mod coords;
pub mod dates;
pub mod dedup;
pub mod enums;
pub mod error;
pub mod frequency;
pub mod geo;
pub mod geocode;
pub mod itu;
pub mod keys;
pub mod models;
pub mod numbers;
pub mod puwg92;
pub mod text;
pub mod units;
