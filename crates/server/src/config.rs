use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use spiderred_core::api::BackendMode;
use spiderred_core::https_fetch::HttpsFetch;

use crate::auth::ApiToken;
use crate::clock::Clock;
use crate::zone::Zone;

/// History may grow the database to this many bytes (ADR-022). Above it the oldest day of
/// history is deleted.
pub const HISTORY_MAX_BYTES: u64 = 100 * 1024 * 1024;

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
    /// How often a connected router is asked for its list of devices (ADR-035).
    pub router_interval: Duration,
    /// How long the router is left alone after it failed three times in a row (ADR-035).
    pub router_backoff: Duration,
    /// How often what was measured is written to the history (ADR-022).
    pub history_flush_interval: Duration,
    /// How often old history is deleted and the size of the database is checked.
    pub history_maintenance_interval: Duration,
    /// The most bytes history may grow the database to.
    pub history_max_bytes: u64,
    /// How often the weekly summary checks whether it is time to send it.
    pub digest_check_interval: Duration,
    /// How often the DNS sensor looks at the network and the switch, and opens or closes its
    /// ports when they changed (ADR-027).
    pub dns_check_interval: Duration,
    /// How often the DNS sensor asks its own ports a question to see that they answer.
    pub dns_self_test_interval: Duration,
    /// How long a lookup may take in all, over every name server, before the device is told
    /// "server failure" so that it tries its backup.
    pub dns_lookup_budget: Duration,
    /// How long a name server is alone with a lookup. After that the next one is asked as well,
    /// and the first answer wins.
    pub dns_hedge_delay: Duration,
    /// A TCP connection to the DNS sensor that sends nothing for this long is closed.
    pub dns_tcp_idle: Duration,
    /// Pass lookups on to these addresses, in this order, instead of the name servers of the PC.
    /// For tests.
    pub dns_upstream_addresses: Vec<SocketAddr>,
    /// How often the rules are looked at to see which of them apply now (ADR-030).
    pub blocking_interval: Duration,
    /// Downloads the block lists (ADR-033). `None` where this backend cannot: the one inside the
    /// desktop app, which cannot block anything either.
    pub list_fetch: Option<Arc<dyn HttpsFetch>>,
    /// How long after the start the lists that are switched on are looked at first.
    pub list_first_look: Duration,
    /// How often the lists that are switched on are looked at.
    pub list_look_every: Duration,
    /// The time zone whose midnight starts a day of history, and that schedules follow.
    pub time_zone: Zone,
    /// The time history is booked at.
    pub clock: Clock,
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
            router_interval: Duration::from_mins(1),
            router_backoff: Duration::from_mins(10),
            history_flush_interval: Duration::from_mins(1),
            history_maintenance_interval: Duration::from_hours(1),
            history_max_bytes: HISTORY_MAX_BYTES,
            digest_check_interval: Duration::from_mins(10),
            dns_check_interval: Duration::from_secs(15),
            dns_self_test_interval: Duration::from_mins(5),
            dns_lookup_budget: Duration::from_secs(2),
            dns_hedge_delay: Duration::from_millis(400),
            dns_tcp_idle: Duration::from_secs(5),
            dns_upstream_addresses: Vec::new(),
            blocking_interval: Duration::from_secs(2),
            list_fetch: None,
            list_first_look: Duration::from_mins(1),
            list_look_every: Duration::from_hours(6),
            time_zone: Zone::system(),
            clock: Clock::system(),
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
