//! Samples how fast this PC moves data every few seconds (two by default, a setting) and keeps the
//! last ten minutes in memory only (ADR-040). Needs no rights, so it runs in every backend.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::api::{LivePoint, LiveSpeed, Settings, Speed};
use spiderred_core::live::LiveState;
use spiderred_core::live_rates::{LiveRing, SpeedReader};
use spiderred_core::net_source::{AdapterCounters, NetReader};
use tokio::sync::{broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::task::blocking;

/// How much time the chart covers.
const KEEP_SECONDS: u64 = 600;

/// Points a slow stream may fall behind before it loses some. The chart does not mind a gap.
const POINT_BACKLOG: usize = 16;

/// The ring of points and how far apart they are. They change together when the person picks
/// another reading time, so they sit behind one lock.
struct Shared {
    ring: LiveRing,
    every: Duration,
}

impl Shared {
    fn new(every: Duration) -> Self {
        Self {
            ring: LiveRing::new(points_kept(every)),
            every,
        }
    }
}

/// Ten minutes of points at `every` each.
fn points_kept(every: Duration) -> usize {
    let secs = every.as_secs().max(1);
    usize::try_from(KEEP_SECONDS / secs).unwrap_or(1).max(1)
}

fn interval_of(settings: &Settings) -> Duration {
    Duration::from_secs(u64::from(settings.live_interval_secs.max(1)))
}

/// What the routes use: the points so far, and new ones as they come.
#[derive(Clone)]
pub(crate) struct LiveSpeedHandle {
    shared: Arc<Mutex<Shared>>,
    points: broadcast::Sender<LivePoint>,
}

impl LiveSpeedHandle {
    /// The points kept so far, oldest first.
    pub(crate) fn snapshot(&self) -> LiveSpeed {
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        LiveSpeed {
            interval_ms: u32::try_from(shared.every.as_millis()).unwrap_or(u32::MAX),
            points: shared.ring.points(),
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
    settings: watch::Receiver<Settings>,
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
        settings: watch::Receiver<Settings>,
        config: &ServerConfig,
    ) -> (Self, LiveSpeedHandle) {
        let every = interval_of(&settings.borrow());
        let (points, _) = broadcast::channel(POINT_BACKLOG);
        let shared = LiveSpeedHandle {
            shared: Arc::new(Mutex::new(Shared::new(every))),
            points,
        };
        let sampler = Self {
            reader,
            live,
            settings,
            clock: config.clock.clone(),
            shared: shared.clone(),
            speed: SpeedReader::new(),
            every,
            last: None,
        };
        (sampler, shared)
    }

    /// Starts over with another time between readings: the old points were spaced differently,
    /// so they would draw a chart with a bend in it.
    fn change_every(&mut self, every: Duration) {
        self.every = every;
        self.speed = SpeedReader::new();
        self.last = None;
        *self
            .shared
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Shared::new(every);
    }

    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        let mut tick = interval(self.every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => self.sample_once().await,
                changed = self.settings.changed() => {
                    if changed.is_err() {
                        // The settings are gone: the server is shutting down.
                        break;
                    }
                    let every = interval_of(&self.settings.borrow_and_update());
                    if every != self.every {
                        self.change_every(every);
                        tick = interval(every);
                        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    }
                }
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
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ring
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
        let (sampler, handle, _) = sampler_with_settings(live);
        (sampler, handle)
    }

    fn sampler_with_settings(
        live: LiveState,
    ) -> (LiveSampler, LiveSpeedHandle, watch::Sender<Settings>) {
        let config = ServerConfig::new(crate::auth::ApiToken::from_hex(&"0".repeat(64)).unwrap());
        let (_, live) = watch::channel(Arc::new(live));
        let (settings, settings_rx) = watch::channel(Settings::default());
        let (sampler, handle) =
            LiveSampler::new(Arc::new(FakeNetSource::new()), live, settings_rx, &config);
        (sampler, handle, settings)
    }

    #[test]
    fn does_keep_ten_minutes_whatever_the_time_between_readings() {
        assert_eq!(points_kept(Duration::from_secs(1)), 600);
        assert_eq!(points_kept(Duration::from_secs(2)), 300);
        assert_eq!(points_kept(Duration::from_secs(5)), 120);
        assert_eq!(points_kept(Duration::from_secs(10)), 60);
    }

    #[test]
    fn does_start_over_when_the_time_between_readings_changes() {
        let (mut sampler, handle, settings) = sampler_with_settings(LiveState::default());
        sampler.add(Some(counters(0)), Duration::ZERO);
        sampler.add(Some(counters(2_000)), Duration::from_secs(2));
        assert_eq!(handle.snapshot().points.len(), 1);
        assert_eq!(handle.snapshot().interval_ms, 2_000);

        settings.send_modify(|settings| settings.live_interval_secs = 5);
        let every = interval_of(&sampler.settings.borrow_and_update());
        sampler.change_every(every);

        let snapshot = handle.snapshot();
        assert_eq!(snapshot.interval_ms, 5_000);
        assert!(
            snapshot.points.is_empty(),
            "points spaced 2 s apart are dropped"
        );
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

        for step in 1..=u64::try_from(points_kept(Duration::from_secs(2)) + 20).unwrap() {
            sampler.add(Some(counters(step * 2_000)), Duration::from_secs(2));
        }

        assert_eq!(
            handle.snapshot().points.len(),
            points_kept(Duration::from_secs(2))
        );
    }
}
