//! A scriptable in-memory [`NetSource`] for tests.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::net_source::{NetSource, NetSourceError, RawConnection, RawNeighbor, RawNetwork};

#[derive(Default)]
struct State {
    network: Option<RawNetwork>,
    neighbors: Vec<RawNeighbor>,
    connections: Vec<RawConnection>,
    fail: bool,
}

/// Returns whatever the test last set. Can also be told to fail.
#[derive(Default)]
pub struct FakeNetSource {
    state: Mutex<State>,
}

impl FakeNetSource {
    /// An empty source: offline, no neighbors, no connections.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the primary network.
    pub fn set_network(&self, network: Option<RawNetwork>) {
        self.state().network = network;
    }

    /// Sets the neighbor table.
    pub fn set_neighbors(&self, neighbors: Vec<RawNeighbor>) {
        self.state().neighbors = neighbors;
    }

    /// Sets the TCP table.
    pub fn set_connections(&self, connections: Vec<RawConnection>) {
        self.state().connections = connections;
    }

    /// Makes every call fail (or succeed again).
    pub fn set_failing(&self, fail: bool) {
        self.state().fail = fail;
    }

    fn check(state: &State) -> Result<(), NetSourceError> {
        if state.fail {
            Err(NetSourceError::Other("fake failure".to_owned()))
        } else {
            Ok(())
        }
    }
}

impl NetSource for FakeNetSource {
    fn network(&self) -> Result<Option<RawNetwork>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.network.clone())
    }

    fn neighbors(&self) -> Result<Vec<RawNeighbor>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.neighbors.clone())
    }

    fn connections(&self) -> Result<Vec<RawConnection>, NetSourceError> {
        let state = self.state();
        Self::check(&state)?;
        Ok(state.connections.clone())
    }
}
