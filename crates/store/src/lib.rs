//! SQLite storage for `SpiderRed`.
//!
//! The API is synchronous. Async code must call it through `tokio::task::spawn_blocking`.
//! All SQL lives in this crate. Schema changes are append-only files in `migrations/`.
#![forbid(unsafe_code)]

mod control;
mod error;
mod history;
mod home_network;
mod lists;
mod router;
mod store;

pub use control::{CreateOutcome, PauseState, UndoOutcome, UpdatedRule};
pub use error::StoreError;
pub use history::{AskedName, LookupActivity, ProgramActivity};
pub use lists::{BlockListRow, CopyCounts};
pub use router::RouterConnection;
pub use store::{MergeOutcome, Store};
