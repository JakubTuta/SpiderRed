//! The home network: a search of the network runs only where the router is the one SpiderRed
//! remembers. The first network a search runs on is remembered as home. On another network the
//! search waits until the person says that network is theirs too.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use spiderred_core::discovery::{HomeCheck, check_home};
use spiderred_core::host::Host;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::{LanProbe, NetReader, RawNetwork};
use spiderred_store::{Store, StoreError};
use tokio::sync::Notify;

use crate::blocking::with_store;
use crate::clock::Clock;
use crate::task::blocking;

/// What came of the person saying this network is theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Accepted {
    /// The router of this network is now the home router.
    Done,
    /// This PC is offline or the router did not answer: there is nothing to remember.
    RouterUnknown,
}

/// How often a person may start a search by hand (ADR-044).
const SEARCH_NOW_EVERY: SignedDuration = SignedDuration::from_secs(60);

/// A person's request to search the network now, at most once a minute.
pub(crate) struct SearchNow {
    wake: Notify,
    last: Mutex<Option<Timestamp>>,
    clock: Clock,
}

impl SearchNow {
    fn new(clock: Clock) -> Self {
        Self {
            wake: Notify::new(),
            last: Mutex::new(None),
            clock,
        }
    }

    /// Wakes the sweeper. `Err` holds the seconds to wait when a search was asked for less than
    /// a minute ago.
    pub(crate) fn ask(&self) -> Result<(), i64> {
        let now = self.clock.now();
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = *last {
            let passed = now.duration_since(before);
            // A clock that went backwards does not lock the button for hours.
            if !passed.is_negative() && passed < SEARCH_NOW_EVERY {
                let wait = SEARCH_NOW_EVERY - passed;
                return Err(wait.as_secs() + i64::from(wait.subsec_nanos() > 0));
            }
        }
        *last = Some(now);
        self.wake.notify_one();
        Ok(())
    }

    /// Completes when a person asked for a search.
    pub(crate) async fn asked(&self) {
        self.wake.notified().await;
    }
}

/// Shared by the sweeper, which asks, and the route, which answers for the person.
pub(crate) struct HomeNetwork {
    reader: Arc<dyn NetReader>,
    probe: Arc<dyn LanProbe>,
    store: Arc<Store>,
    /// Wakes the sweeper after the person accepted a network.
    pub(crate) accepted: Notify,
    /// Wakes the sweeper when the person presses "Search now".
    pub(crate) search_now: SearchNow,
}

impl HomeNetwork {
    pub(crate) fn new(host: &Host, store: Arc<Store>, clock: Clock) -> Self {
        Self {
            reader: Arc::clone(&host.reader),
            probe: Arc::clone(&host.probe),
            store,
            accepted: Notify::new(),
            search_now: SearchNow::new(clock),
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
        let net = blocking(move || reader.network()).await.ok().flatten();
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
        blocking(move || probe.arp_probe(gateway))
            .await
            .ok()
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::Duration;

    use super::*;

    fn button() -> (SearchNow, Arc<AtomicI64>) {
        let ms = Arc::new(AtomicI64::new(1_800_000_000_000));
        let reader = Arc::clone(&ms);
        let clock = Clock::from_fn(move || {
            Timestamp::from_millisecond(reader.load(Ordering::SeqCst)).unwrap()
        });
        (SearchNow::new(clock), ms)
    }

    #[test]
    fn lets_the_first_press_through_and_makes_the_next_wait() {
        let (button, ms) = button();

        assert_eq!(button.ask(), Ok(()));
        ms.fetch_add(20_500, Ordering::SeqCst);

        assert_eq!(button.ask(), Err(40), "39.5 seconds are left, shown as 40");
    }

    #[test]
    fn lets_a_press_through_after_a_minute() {
        let (button, ms) = button();
        assert_eq!(button.ask(), Ok(()));

        ms.fetch_add(60_000, Ordering::SeqCst);

        assert_eq!(button.ask(), Ok(()));
    }

    #[test]
    fn does_not_lock_the_button_when_the_clock_goes_back() {
        let (button, ms) = button();
        assert_eq!(button.ask(), Ok(()));

        ms.fetch_sub(3_600_000, Ordering::SeqCst);

        assert_eq!(button.ask(), Ok(()));
    }

    #[tokio::test]
    async fn wakes_the_one_that_waits_for_a_press() {
        let (button, _) = button();
        let button = Arc::new(button);
        let waiting = tokio::spawn({
            let button = Arc::clone(&button);
            async move { button.asked().await }
        });

        assert_eq!(button.ask(), Ok(()));

        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn does_not_wake_anyone_for_a_press_that_was_refused() {
        let (button, _) = button();
        assert_eq!(button.ask(), Ok(()));
        button.asked().await;

        assert!(button.ask().is_err());

        let woke = tokio::time::timeout(Duration::from_millis(50), button.asked()).await;
        assert!(woke.is_err(), "a refused press must not start a search");
    }
}
