//! Connection quality (ADR-041): every few seconds one echo request goes to the router and one to
//! the name server this PC uses on the internet. The last ten minutes stay in memory for the
//! chart, and the counts of each minute go to the history.

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::HistoryResolution;
use spiderred_core::api::{Quality, Settings};
use spiderred_core::history::bucket_start;
use spiderred_core::live::Resource;
use spiderred_core::net_source::{EchoProbe, NetReader};
use spiderred_core::quality::{self, Row, Target, Totals, Window};
use spiderred_store::Store;
use tokio::sync::{broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::blocking::with_store;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::task::blocking;
use crate::zone::Zone;

/// Minutes of counts kept when the database cannot be written.
const MAX_PENDING_MINUTES: usize = 60;

/// One link: where requests go, and what came back lately.
#[derive(Default)]
struct Link {
    address: Option<Ipv4Addr>,
    window: Window,
}

impl Link {
    /// Adds an answer. A new address starts a new window: the old numbers were about another link.
    fn push(&mut self, address: Ipv4Addr, answer: Option<Duration>) {
        if self.address != Some(address) {
            self.window.clear();
            self.address = Some(address);
        }
        self.window.push(answer);
    }

    fn clear(&mut self) {
        self.address = None;
        self.window.clear();
    }
}

#[derive(Default)]
struct Shared {
    home: Link,
    internet: Link,
}

/// What the routes use: what the last requests showed.
#[derive(Clone)]
pub(crate) struct QualityHandle {
    shared: Arc<Mutex<Shared>>,
    settings: watch::Receiver<Settings>,
    every: Duration,
}

impl QualityHandle {
    /// What the last requests show, in words and numbers.
    pub(crate) fn snapshot(&self) -> Quality {
        let enabled = self.settings.borrow().quality_check;
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        let link = |target: Target, link: &Link| {
            link.address
                .and_then(|address| link.window.link(target, address))
        };
        let (home, internet) = if enabled {
            (
                link(Target::Home, &shared.home),
                link(Target::Internet, &shared.internet),
            )
        } else {
            (None, None)
        };
        let summary = if enabled {
            quality::summary(home.as_ref(), internet.as_ref())
        } else {
            "The connection check is switched off.".to_owned()
        };
        Quality {
            enabled,
            home,
            internet,
            summary,
            every_seconds: u32::try_from(self.every.as_secs()).unwrap_or(u32::MAX),
        }
    }
}

/// The counts of the minute that is running.
struct Minute {
    start: Timestamp,
    home: Totals,
    internet: Totals,
}

/// What one round of requests found out.
struct Round {
    home: Option<(Ipv4Addr, Option<Duration>)>,
    internet: Option<(Ipv4Addr, Option<Duration>)>,
}

/// Sends the requests and keeps the numbers.
pub(crate) struct QualityChecker {
    reader: Arc<dyn NetReader>,
    echo: Arc<dyn EchoProbe>,
    store: Arc<Store>,
    settings: watch::Receiver<Settings>,
    events: broadcast::Sender<Resource>,
    gate: Arc<tokio::sync::Mutex<u64>>,
    deletions_seen: u64,
    clock: Clock,
    time_zone: Zone,
    every: Duration,
    timeout: Duration,
    shared: Arc<Mutex<Shared>>,
    minute: Option<Minute>,
    pending: VecDeque<Vec<Row>>,
}

impl QualityChecker {
    pub(crate) fn new(
        host: &spiderred_core::host::Host,
        store: Arc<Store>,
        settings: watch::Receiver<Settings>,
        events: broadcast::Sender<Resource>,
        gate: Arc<tokio::sync::Mutex<u64>>,
        config: &ServerConfig,
    ) -> (Self, QualityHandle) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let handle = QualityHandle {
            shared: Arc::clone(&shared),
            settings: settings.clone(),
            every: config.quality_interval,
        };
        let checker = Self {
            reader: Arc::clone(&host.reader),
            echo: Arc::clone(&host.echo),
            store,
            settings,
            events,
            gate,
            deletions_seen: 0,
            clock: config.clock.clone(),
            time_zone: config.time_zone.clone(),
            every: config.quality_interval,
            timeout: config.echo_timeout,
            shared,
            minute: None,
            pending: VecDeque::new(),
        };
        (checker, handle)
    }

    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.check_once().await,
            }
        }
        self.finish_minute();
        self.save().await;
        tracing::debug!("connection check stopped");
    }

    /// One round: asks the router and the name server, if the check is on.
    pub(crate) async fn check_once(&mut self) {
        if !self.settings.borrow().quality_check {
            self.stop_checking().await;
            return;
        }
        let reader = Arc::clone(&self.reader);
        let echo = Arc::clone(&self.echo);
        let timeout = self.timeout;
        let round = blocking(move || {
            Ok::<_, spiderred_core::net_source::NetSourceError>(ask(
                reader.as_ref(),
                echo.as_ref(),
                timeout,
            ))
        })
        .await
        .unwrap_or(Round {
            home: None,
            internet: None,
        });
        self.take(round).await;
    }

    /// Nothing is sent while the check is off: forget what was shown and write the last minute.
    async fn stop_checking(&mut self) {
        {
            let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
            shared.home.clear();
            shared.internet.clear();
        }
        if self.minute.is_some() {
            self.finish_minute();
            self.save().await;
        }
        let _ = self.events.send(Resource::Quality);
    }

    async fn take(&mut self, round: Round) {
        {
            let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
            match round.home {
                Some((address, answer)) => shared.home.push(address, answer),
                None => shared.home.clear(),
            }
            match round.internet {
                Some((address, answer)) => shared.internet.push(address, answer),
                None => shared.internet.clear(),
            }
        }
        let now = self.clock.now();
        let start = bucket_start(HistoryResolution::Minute, now, &self.time_zone.get());
        if self
            .minute
            .as_ref()
            .is_some_and(|minute| minute.start != start)
        {
            self.finish_minute();
        }
        let minute = self.minute.get_or_insert(Minute {
            start,
            home: Totals::default(),
            internet: Totals::default(),
        });
        if let Some((_, answer)) = round.home {
            minute.home.record(answer);
        }
        if let Some((_, answer)) = round.internet {
            minute.internet.record(answer);
        }
        // Nobody watching is normal.
        let _ = self.events.send(Resource::Quality);
        if !self.pending.is_empty() {
            self.save().await;
        }
    }

    /// Closes the minute that is running: its counts wait to be written.
    pub(crate) fn finish_minute(&mut self) {
        let Some(minute) = self.minute.take() else {
            return;
        };
        let zone = self.time_zone.get();
        let mut rows = Vec::new();
        for (target, totals) in [
            (Target::Home, minute.home),
            (Target::Internet, minute.internet),
        ] {
            if !totals.is_empty() {
                rows.extend(quality::rows(minute.start, target, totals, &zone));
            }
        }
        if rows.is_empty() {
            return;
        }
        if self.pending.len() >= MAX_PENDING_MINUTES {
            self.pending.pop_front();
        }
        self.pending.push_back(rows);
    }

    /// Writes the closed minutes. What cannot be written is kept for the next try.
    pub(crate) async fn save(&mut self) {
        let gate = Arc::clone(&self.gate);
        // Waits for a delete that is running, so nothing is written after it.
        let deletions = gate.lock().await;
        if *deletions != self.deletions_seen {
            self.deletions_seen = *deletions;
            self.pending.clear();
            self.minute = None;
        }
        while let Some(rows) = self.pending.front().cloned() {
            if let Err(error) =
                with_store(&self.store, move |store| store.record_quality(&rows)).await
            {
                tracing::warn!(%error, "could not save the connection quality");
                return;
            }
            self.pending.pop_front();
        }
    }

    /// Closes the running minute and writes it. For tests: the real check does this when the
    /// minute changes.
    pub(crate) async fn save_now(&mut self) {
        self.finish_minute();
        self.save().await;
    }
}

/// Sends the requests. Blocks for up to two timeouts.
fn ask(reader: &dyn NetReader, echo: &dyn EchoProbe, timeout: Duration) -> Round {
    let net = match reader.network() {
        Ok(Some(net)) => net,
        Ok(None) => {
            return Round {
                home: None,
                internet: None,
            };
        }
        Err(error) => {
            tracing::debug!(%error, "could not read the network for the connection check");
            return Round {
                home: None,
                internet: None,
            };
        }
    };
    let send = |target: Ipv4Addr| {
        let answer = echo.echo(target, timeout).unwrap_or_else(|error| {
            tracing::debug!(%error, "could not send an echo request");
            None
        });
        (target, answer)
    };
    Round {
        home: net.gateway_v4().map(send),
        internet: net.internet_dns_v4().map(send),
    }
}
