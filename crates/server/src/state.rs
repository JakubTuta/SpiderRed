use std::sync::Arc;
use std::time::Instant;

use std::net::SocketAddr;

use spiderred_core::api::{BackendMode, DnsSensorStatus, Settings};
use spiderred_core::host::ServiceHost;
use spiderred_core::live::{LiveState, Resource};
use spiderred_core::net_source::{LanProbe, NetReader};
use spiderred_store::Store;
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;
use crate::blocking::BlockingHandle;
use crate::clock::Clock;
use crate::feed::FeedLog;
use crate::home_network::HomeNetwork;
use crate::list_fetcher::ListsHandle;
use crate::live_speed::LiveSpeedHandle;
use crate::quality::QualityHandle;
use crate::router::RouterHandle;
use crate::zone::Zone;

/// Shared state handed to every request handler.
#[derive(Clone)]
pub(crate) struct AppState {
    /// Latest view of the network, published by the monitor.
    pub live: watch::Receiver<Arc<LiveState>>,
    /// Change notifications for server-sent events.
    pub events: broadcast::Sender<Resource>,
    /// The device database.
    pub store: Arc<Store>,
    /// The saved settings. The sweeper watches this to start and stop searching.
    pub settings: Arc<watch::Sender<Settings>>,
    /// Wakes the monitor to rebuild its view right away (after a rename).
    pub refresh: Arc<Notify>,
    /// Counts how often all history was deleted. The monitor holds the lock while it saves
    /// history and the delete holds it while it runs, so the two never overlap, and the monitor
    /// drops what it had not saved when the count moved (ADR-022).
    pub history_gate: Arc<tokio::sync::Mutex<u64>>,
    /// The time history is booked at.
    pub clock: Clock,
    /// The time zone whose midnight starts a day of history.
    pub time_zone: Zone,
    /// When the server started.
    pub started: Instant,
    /// Cancelled when the server shuts down; ends long-lived streams.
    pub shutdown: CancellationToken,
    /// The last few alerts, for the desktop app to show (ADR-020).
    pub alerts: AlertLog,
    /// What only the Windows Service has, or `None` for a backend that runs as the signed-in user
    ///. `GET /api/v1/health` reports which.
    pub service: Option<ServiceHost>,
    /// How the DNS sensor is doing (ADR-027).
    pub dns_status: watch::Receiver<DnsSensorStatus>,
    /// Reads this PC's network, to find the router.
    pub reader: Arc<dyn NetReader>,
    /// Asks the router a question.
    pub probe: Arc<dyn LanProbe>,
    /// The address this server listens on: the far end of every request.
    pub local_addr: SocketAddr,
    /// How blocking is doing, and how to wake the task that applies the rules (ADR-030).
    pub blocking: BlockingHandle,
    /// How the download of the block lists is going, and how to ask for one (ADR-033).
    pub lists: ListsHandle,
    /// How the router connector is doing, and how to wake it (ADR-035).
    pub router: RouterHandle,
    /// The last minutes of speed, and new points as they are measured (ADR-040).
    pub live_speed: LiveSpeedHandle,
    /// What the echo requests to the router and the name server showed lately.
    pub quality: QualityHandle,
    /// What happens on the network, line by line, in memory only (ADR-043).
    pub feed: Arc<FeedLog>,
    /// Tells the home network from another one, and takes the person's word that a network is theirs.
    pub home: Arc<HomeNetwork>,
}

impl AppState {
    /// Where this backend runs, as `GET /api/v1/health` reports it.
    pub(crate) const fn mode(&self) -> BackendMode {
        if self.service.is_some() {
            BackendMode::Service
        } else {
            BackendMode::InProcess
        }
    }
}
