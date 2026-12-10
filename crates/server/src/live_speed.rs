//! Samples how fast this PC moves data every two seconds and keeps the last ten minutes in
//! memory only (ADR-040). Needs no rights, so it runs in every backend.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::api::{LivePoint, LiveSpeed, Speed};
use spiderred_core::live::LiveState;
use spiderred_core::live_rates::{LiveRing, SpeedReader};
use spiderred_core::net_source::{AdapterCounters, NetReader};
use tokio::sync::{broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::task::blocking;

/// Ten minutes of points at two seconds each.
const KEEP_POINTS: usize = 300;

/// Points a slow stream may fall behind before it loses some. The chart does not mind a gap.
const POINT_BACKLOG: usize = 16;

/// What the routes use: the points so far, and new ones as they come.
#[derive(Clone)]
pub(crate) struct LiveSpeedHandle {
    ring: Arc<Mutex<LiveRing>>,
    points: broadcast::Sender<LivePoint>,
    every: Duration,
}

impl LiveSpeedHandle {
    /// The points kept so far, oldest first.
    pub(crate) fn snapshot(&self) -> LiveSpeed {
        let points = self
            .ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .points();
        LiveSpeed {
            interval_ms: u32::try_from(self.every.as_millis()).unwrap_or(u32::MAX),
            points,
        }
    }

    /// Every point from now on.
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<LivePoint> {
        self.points.subscribe()
    }
}

/// Reads the adapter counters on a timer.
pub(crate) struct LiveSampler {
    reader: Arc<dyn NetReader>,
    live: watch::Receiver<Arc<LiveState>>,
    clock: Clock,
    shared: LiveSpeedHandle,
    speed: SpeedReader,
    every: Duration,
    last: Option<Instant>,
}

impl LiveSampler {
    pub(crate) fn new(
        reader: Arc<dyn NetReader>,
        live: watch::Receiver<Arc<LiveState>>,
        config: &ServerConfig,
    ) -> (Self, LiveSpeedHandle) {
        let (points, _) = broadcast::channel(POINT_BACKLOG);
        let shared = LiveSpeedHandle {
            ring: Arc::new(Mutex::new(LiveRing::new(KEEP_POINTS))),
            points,
            every: config.live_interval,
        };
        let sampler = Self {
            reader,
            live,
            clock: config.clock.clone(),
            shared: shared.clone(),
            speed: SpeedReader::new(),
            every: config.live_interval,
            last: None,
        };
        (sampler, shared)
    }

    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.sample_once().await,
            }
        }
        tracing::debug!("live speed stopped");
    }

    /// Reads the counters once and adds a point.
    pub(crate) async fn sample_once(&mut self) {
        let now = Instant::now();
        let elapsed = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);
        self.sample_after(elapsed).await;
    }

    /// Reads the counters once, `elapsed` after the reading before, and adds a point.
    pub(crate) async fn sample_after(&mut self, elapsed: Duration) {
        let reader = Arc::clone(&self.reader);
        let counters = match blocking(move || reader.adapter_counters()).await {
            Ok(counters) => counters,
            Err(error) => {
                tracing::debug!(%error, "could not read the adapter counters");
                None
            }
        };
        self.add(counters, elapsed);
    }

    fn add(&mut self, counters: Option<AdapterCounters>, elapsed: Duration) {
        let Some(this_pc) = self.speed.push(counters, elapsed) else {
            return;
        };
        let whole_home = self.live.borrow().network.home_traffic.map(|home| Speed {
            download_bytes_per_sec: home.download_bytes_per_sec,
            upload_bytes_per_sec: home.upload_bytes_per_sec,
        });
        let point = LivePoint {
            at: self.clock.now(),
            this_pc,
            whole_home,
        };
        self.shared
            .ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(point.clone());
        // Nobody may be listening: the window can be closed.
        let _ = self.shared.points.send(point);
    }
}

#[cfg(test)]
mod tests {
    use spiderred_core::api::HomeTraffic;
    use spiderred_core::fake::FakeNetSource;

    use super::*;

    fn counters(received: u64) -> AdapterCounters {
        AdapterCounters {
            interface_index: 1,
            received_bytes: received,
            sent_bytes: 0,
            receive_errors: 0,
            receive_discards: 0,
            send_errors: 0,
            send_discards: 0,
        }
    }

    fn sampler(live: LiveState) -> (LiveSampler, LiveSpeedHandle) {
        let config = ServerConfig::new(crate::auth::ApiToken::from_hex(&"0".repeat(64)).unwrap());
        let (_, live) = watch::channel(Arc::new(live));
        LiveSampler::new(Arc::new(FakeNetSource::new()), live, &config)
    }

    #[test]
    fn does_copy_whole_home_speed_from_the_router_reading() {
        let mut state = LiveState::default();
        state.network.home_traffic = Some(HomeTraffic {
            download_bytes_per_sec: 7_000,
            upload_bytes_per_sec: 300,
            measured_at: jiff::Timestamp::UNIX_EPOCH,
        });
        let (mut sampler, handle) = sampler(state);

        sampler.add(Some(counters(0)), Duration::ZERO);
        sampler.add(Some(counters(2_000)), Duration::from_secs(2));

        let points = handle.snapshot().points;
        assert_eq!(points.len(), 1);
        assert_eq!(
            points[0].whole_home,
            Some(Speed {
                download_bytes_per_sec: 7_000,
                upload_bytes_per_sec: 300,
            })
        );
        assert_eq!(points[0].this_pc.download_bytes_per_sec, 1_000);
    }

    #[test]
    fn does_leave_whole_home_empty_without_a_router_reading() {
        let (mut sampler, handle) = sampler(LiveState::default());

        sampler.add(Some(counters(0)), Duration::ZERO);
        sampler.add(Some(counters(2_000)), Duration::from_secs(2));

        assert_eq!(handle.snapshot().points[0].whole_home, None);
    }

    #[test]
    fn does_hand_each_point_to_listeners() {
        let (mut sampler, handle) = sampler(LiveState::default());
        let mut listener = handle.subscribe();

        sampler.add(Some(counters(0)), Duration::ZERO);
        sampler.add(Some(counters(4_000)), Duration::from_secs(2));

        let point = listener.try_recv().unwrap();
        assert_eq!(point.this_pc.download_bytes_per_sec, 2_000);
    }

    #[test]
    fn does_keep_only_the_last_ten_minutes() {
        let (mut sampler, handle) = sampler(LiveState::default());
        sampler.add(Some(counters(0)), Duration::ZERO);

        for step in 1..=u64::try_from(KEEP_POINTS + 20).unwrap() {
            sampler.add(Some(counters(step * 2_000)), Duration::from_secs(2));
        }

        assert_eq!(handle.snapshot().points.len(), KEEP_POINTS);
    }
}
