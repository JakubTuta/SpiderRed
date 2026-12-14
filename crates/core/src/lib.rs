//! Pure domain model, API types and logic for `SpiderRed`.
//!
//! This crate performs no I/O. The operating system is reached only through the traits of
//! [`net_source`], which other crates implement and [`host::Host`] bundles.
#![forbid(unsafe_code)]

pub mod alerts;
pub mod api;
pub mod blocklists;
pub mod connections;
pub mod control;
pub mod device_kind;
pub mod devices;
pub mod directory;
pub mod discovery;
pub mod dns_cache;
pub mod dns_sensor;
pub mod etw;
#[cfg(any(test, feature = "testing"))]
pub mod fake;
pub mod feed;
pub mod filter;
pub mod history;
pub mod home_traffic;
pub mod host;
pub mod https_fetch;
pub mod insights;
pub mod lan;
pub mod live;
pub mod live_rates;
pub mod model;
pub mod net_source;
pub mod network;
pub mod open_connections;
pub mod oui;
pub mod plain;
pub mod presence;
pub mod program_files;
pub mod public_suffix;
pub mod quality;
pub mod router;
pub mod speed_test;
pub mod traffic;
