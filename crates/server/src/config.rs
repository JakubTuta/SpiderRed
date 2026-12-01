use std::net::SocketAddr;
use std::time::Duration;

/// Settings for the server and its monitor loop.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Web origins allowed to call the API from a browser, for example `http://tauri.localhost`.
    pub allowed_origins: Vec<String>,
    /// How often the TCP connection table is read.
    pub connections_interval: Duration,
    /// How often the adapter and neighbor tables are read.
    pub network_interval: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            allowed_origins: vec!["http://tauri.localhost".to_owned()],
            connections_interval: Duration::from_secs(2),
            network_interval: Duration::from_secs(5),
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
