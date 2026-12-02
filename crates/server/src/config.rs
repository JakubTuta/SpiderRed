use std::net::SocketAddr;
use std::time::Duration;

use spiderred_core::api::BackendMode;

use crate::auth::ApiToken;

/// Settings for the server and its monitor loop.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// The token every request must carry (ADR-019).
    pub api_token: ApiToken,
    /// Where this backend runs. Only reported to clients (ADR-020).
    pub mode: BackendMode,
    /// Web origins allowed to call the API from a browser, for example `http://tauri.localhost`.
    pub allowed_origins: Vec<String>,
    /// How often the TCP connection table is read.
    pub connections_interval: Duration,
    /// How often the adapter and neighbor tables are read.
    pub network_interval: Duration,
    /// How often "Search my network" sweeps the local subnet while it is on (ADR-015).
    pub sweep_interval: Duration,
    /// Minimum pause between two address probes of a sweep (ADR-015).
    pub probe_spacing: Duration,
    /// Most address probes waiting for an answer at once (ADR-015).
    pub max_probes_in_flight: usize,
    /// How long a name search waits for answers to a question sent to the whole network.
    /// A question to one device waits half as long.
    pub name_window: Duration,
    /// How often the router's byte counters are read while "Search my network" is on
    /// (ADR-017).
    pub home_traffic_interval: Duration,
}

impl ServerConfig {
    /// The usual settings, with `api_token` as the secret every request must carry.
    #[must_use]
    pub fn new(api_token: ApiToken) -> Self {
        Self {
            api_token,
            mode: BackendMode::InProcess,
            allowed_origins: vec!["http://tauri.localhost".to_owned()],
            connections_interval: Duration::from_secs(2),
            network_interval: Duration::from_secs(5),
            sweep_interval: Duration::from_mins(5),
            probe_spacing: Duration::from_millis(20),
            max_probes_in_flight: 8,
            name_window: Duration::from_millis(1500),
            home_traffic_interval: Duration::from_secs(10),
        }
    }
}

/// Why the server could not start or stopped.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The listener is bound to an address that is not loopback.
    #[error("refusing to serve on {0}: only loopback addresses are allowed")]
    NotLoopback(SocketAddr),
    /// A network I/O error.
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
}
