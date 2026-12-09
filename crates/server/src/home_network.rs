//! The home network: a search of the network runs only where the router is the one SpiderRed
//! remembers. The first network a search runs on is remembered as home. On another network the
//! search waits until the person says that network is theirs too.

use std::sync::Arc;

use jiff::Timestamp;
use spiderred_core::discovery::{HomeCheck, check_home};
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{LanProbe, NetReader, RawNetwork};
use spiderred_store::{Store, StoreError};
use tokio::sync::Notify;

use crate::blocking::with_store;

/// What came of the person saying this network is theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Accepted {
    /// The router of this network is now the home router.
    Done,
    /// This PC is offline or the router did not answer: there is nothing to remember.
    RouterUnknown,
}

/// Shared by the sweeper, which asks, and the route, which answers for the person.
pub(crate) struct HomeNetwork {
    reader: Arc<dyn NetReader>,
    probe: Arc<dyn LanProbe>,
    store: Arc<Store>,
    /// Wakes the sweeper after the person accepted a network.
    pub(crate) accepted: Notify,
}

impl HomeNetwork {
    pub(crate) fn new(host: &Host, store: Arc<Store>) -> Self {
        Self {
            reader: Arc::clone(&host.reader),
            probe: Arc::clone(&host.probe),
            store,
            accepted: Notify::new(),
        }
    }

    /// Whether `net` may be searched. Remembers it as the home network when none is yet.
    /// A failure to read what is remembered counts as "cannot tell": nothing is searched.
    pub(crate) async fn check(&self, net: &RawNetwork) -> HomeCheck {
        let saved = match with_store(&self.store, Store::home_gateway).await {
            Ok(saved) => saved,
            Err(error) => {
                tracing::warn!(%error, "could not read the home network");
                return HomeCheck::Unsure;
            }
        };
        let router = self.router_mac(net).await;
        let check = check_home(saved, router);
        if let HomeCheck::Remember(mac) = check
            && let Err(error) = self.save(mac).await
        {
            // The search is still fine: nothing else is remembered. It tries again next time.
            tracing::warn!(%error, "could not remember the home network");
        }
        check
    }

    /// Makes the network this PC is on the home network.
    pub(crate) async fn accept(&self) -> Result<Accepted, StoreError> {
        let reader = Arc::clone(&self.reader);
        let net = tokio::task::spawn_blocking(move || reader.network().ok().flatten())
            .await
            .unwrap_or(None);
        let Some(net) = net else {
            return Ok(Accepted::RouterUnknown);
        };
        let Some(router) = self.router_mac(&net).await else {
            return Ok(Accepted::RouterUnknown);
        };
        self.save(router).await?;
        self.accepted.notify_one();
        Ok(Accepted::Done)
    }

    async fn save(&self, router: MacAddress) -> Result<(), StoreError> {
        with_store(&self.store, move |store| {
            store.set_home_gateway(router, Timestamp::now())
        })
        .await
    }

    /// The hardware address of the router of `net`. `None` when there is no IPv4 router or it
    /// does not answer.
    async fn router_mac(&self, net: &RawNetwork) -> Option<MacAddress> {
        let gateway = net.gateway_v4()?;
        let probe = Arc::clone(&self.probe);
        tokio::task::spawn_blocking(move || probe.arp_probe(gateway).ok().flatten())
            .await
            .unwrap_or(None)
    }
}
