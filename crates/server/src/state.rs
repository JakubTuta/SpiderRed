use std::sync::Arc;
use std::time::Instant;

use spiderred_core::api::{BackendMode, Settings};
use spiderred_core::live::{LiveState, Resource};
use spiderred_store::Store;
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::alert_log::AlertLog;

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
    /// When the server started.
    pub started: Instant,
    /// Cancelled when the server shuts down; ends long-lived streams.
    pub shutdown: CancellationToken,
    /// The last few alerts, for the desktop app to show (ADR-020).
    pub alerts: AlertLog,
    /// Where this backend runs, as reported by `GET /api/v1/health`.
    pub mode: BackendMode,
}
