//! The monitor loop: polls the operating system, saves devices, publishes the live view.

use std::sync::Arc;

use jiff::Timestamp;
use spiderred_core::connections::build_connections;
use spiderred_core::devices::{Sighting, StoredDevice, build_devices, sightings};
use spiderred_core::live::{LiveState, Resource, changed_resources};
use spiderred_core::net_source::{NetSource, NetSourceError, RawConnection, RawNetwork};
use spiderred_core::network::network_summary;
use spiderred_store::{Store, StoreError};
use tokio::sync::{Notify, broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::config::ServerConfig;

/// Owns the latest raw readings and republishes the live view when something changes.
pub(crate) struct Monitor {
    source: Arc<dyn NetSource>,
    store: Arc<Store>,
    live: watch::Sender<Arc<LiveState>>,
    events: broadcast::Sender<Resource>,
    refresh: Arc<Notify>,
    config: ServerConfig,

    network: Option<RawNetwork>,
    sightings: Vec<Sighting>,
    stored: Vec<StoredDevice>,
    connections: Vec<RawConnection>,
    failing: bool,
}

impl Monitor {
    pub(crate) fn new(
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        live: watch::Sender<Arc<LiveState>>,
        events: broadcast::Sender<Resource>,
        refresh: Arc<Notify>,
        config: ServerConfig,
    ) -> Self {
        Self {
            source,
            store,
            live,
            events,
            refresh,
            config,
            network: None,
            sightings: Vec::new(),
            stored: Vec::new(),
            connections: Vec::new(),
            failing: false,
        }
    }

    /// Reads everything once, so the API has data before it starts answering.
    pub(crate) async fn poll_now(&mut self) {
        self.poll_network().await;
        self.poll_connections().await;
    }

    /// Runs until `shutdown` is cancelled.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut network_tick = interval(self.config.network_interval);
        let mut connections_tick = interval(self.config.connections_interval);
        for tick in [&mut network_tick, &mut connections_tick] {
            tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        }
        // The first tick of an interval fires immediately; `poll_now` already did that work.
        network_tick.tick().await;
        connections_tick.tick().await;

        let refresh = Arc::clone(&self.refresh);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = network_tick.tick() => self.poll_network().await,
                _ = connections_tick.tick() => self.poll_connections().await,
                () = refresh.notified() => self.reload_devices().await,
            }
        }
        tracing::debug!("monitor stopped");
    }

    async fn poll_network(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || -> Result<_, NetSourceError> {
            let network = source.network()?;
            let neighbors = source.neighbors()?;
            Ok((network, neighbors))
        })
        .await;

        let (network, neighbors) = match flatten(read) {
            Ok(values) => values,
            Err(error) => {
                self.note_failure("reading the network", &error);
                return;
            }
        };

        self.sightings = network
            .as_ref()
            .map(|net| sightings(net, &neighbors))
            .unwrap_or_default();
        self.network = network;

        let store = Arc::clone(&self.store);
        let to_save = self.sightings.clone();
        let saved = tokio::task::spawn_blocking(move || -> Result<_, StoreError> {
            store.record_sightings(&to_save, Timestamp::now())?;
            store.list_devices()
        })
        .await;
        match flatten(saved) {
            Ok(stored) => {
                self.stored = stored;
                self.note_success();
            }
            Err(error) => self.note_failure("saving devices", &error),
        }
        self.publish();
    }

    async fn poll_connections(&mut self) {
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || source.connections()).await;
        match flatten(read) {
            Ok(connections) => {
                self.connections = connections;
                self.note_success();
                self.publish();
            }
            Err(error) => self.note_failure("reading connections", &error),
        }
    }

    /// Reloads stored devices (after a rename) and republishes.
    async fn reload_devices(&mut self) {
        let store = Arc::clone(&self.store);
        let loaded = tokio::task::spawn_blocking(move || store.list_devices()).await;
        match flatten(loaded) {
            Ok(stored) => {
                self.stored = stored;
                self.publish();
            }
            Err(error) => self.note_failure("loading devices", &error),
        }
    }

    fn publish(&self) {
        let devices = build_devices(&self.stored, &self.sightings, self.network.as_ref());
        let next = LiveState {
            network: network_summary(self.network.as_ref(), &devices),
            connections: build_connections(&self.connections, &devices, self.network.as_ref()),
            devices,
        };
        let changed = changed_resources(&self.live.borrow(), &next);
        if changed.is_empty() {
            return;
        }
        self.live.send_replace(Arc::new(next));
        for resource in changed {
            // No receivers is normal: nobody is watching right now.
            let _ = self.events.send(resource);
        }
    }

    /// Logs the first failure of a streak as a warning and the rest at debug level.
    fn note_failure(&mut self, doing: &str, error: &dyn std::fmt::Display) {
        if self.failing {
            tracing::debug!(%error, "still failing while {doing}");
        } else {
            self.failing = true;
            tracing::warn!(%error, "problem while {doing}; will keep trying");
        }
    }

    fn note_success(&mut self) {
        if self.failing {
            self.failing = false;
            tracing::info!("recovered");
        }
    }
}

/// Merges a `spawn_blocking` join error with the task's own error.
fn flatten<T, E>(result: Result<Result<T, E>, tokio::task::JoinError>) -> Result<T, String>
where
    E: std::fmt::Display,
{
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(error.to_string()),
        Err(join_error) => Err(format!("background task failed: {join_error}")),
    }
}
