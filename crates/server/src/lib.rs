//! `SpiderRed` HTTP API (`/api/v1`), live monitor loop and server-sent events.
//!
//! The server only listens on the loopback interface, checks the `Host` and `Origin` headers of
//! every request and requires a bearer token (ADR-019). It never imports the Windows layer: the
//! operating system is passed in as a [`spiderred_core::host::Host`] by the binary that starts it.
#![forbid(unsafe_code)]

mod alert_log;
mod announcer;
mod app;
mod auth;
mod blocking;
mod blocking_routes;
mod caller;
mod clock;
mod config;
mod digest;
mod dns_sensor;
mod endpoint;
mod error;
mod feed;
mod history_keeper;
mod history_routes;
mod home_network;
mod home_traffic;
mod insight_routes;
mod list_fetcher;
mod list_routes;
mod live_speed;
mod monitor;
mod name_filter;
mod namer;
mod quality;
mod report;
mod router;
mod router_routes;
mod routes;
mod security;
mod state;
mod sweeper;
mod task;
mod zone;

pub use app::{App, run};
pub use auth::{ApiToken, TokenError};
pub use clock::Clock;
pub use config::{HISTORY_MAX_BYTES, ServerConfig, ServerError};
pub use endpoint::{DATA_FOLDER, ENDPOINT_FILE, Endpoint, EndpointError, data_dir_beside};
pub use spiderred_core::alerts::{AlertDevice, NewDeviceAlert, ToastText};
pub use zone::Zone;
