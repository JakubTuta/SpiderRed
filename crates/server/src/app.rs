use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::middleware::from_fn_with_state;
use spiderred_core::alerts::NewDeviceAlert;
use spiderred_core::api::{DnsSensorStatus, Settings};
use spiderred_core::host::Host;
use spiderred_core::live::{LiveState, Resource};
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio_util::sync::CancellationToken;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::alert_log::AlertLog;
use crate::announcer::Announcer;
use crate::auth::{ApiToken, require_token};
use crate::blocking::{Blocker, BlockingHandle, Links, with_store};
use crate::config::{ServerConfig, ServerError};
use crate::digest::DigestSender;
use crate::dns_sensor::DnsSensor;
use crate::feed::FeedLog;
use crate::history_keeper::HistoryKeeper;
use crate::home_network::HomeNetwork;
use crate::home_traffic::HomeTrafficPoller;
use crate::list_fetcher::ListFetcher;
use crate::live_speed::{LiveSampler, LiveSpeedHandle};
use crate::monitor::Monitor;
use crate::name_filter;
use crate::quality::{QualityChecker, QualityHandle};
use crate::router::{RouterHandle, RouterPoller};
use crate::routes;
use crate::security::{Guard, guard};
use crate::state::AppState;
use crate::sweeper::{Sweeper, UPDATE_BACKLOG};

/// Capacity of the new-device alert channel. Alerts are rare and read at once.
const ALERT_BACKLOG: usize = 16;

/// Capacity of the change-notification channel. A client that falls further behind gets `resync`.
const EVENT_BACKLOG: usize = 64;

/// A prepared server: router, monitor and sweeper, not yet listening.
///
/// Most code should call [`run`]. Tests use this type to drive the router directly.
pub struct App {
    router: Router,
    monitor: Monitor,
    sweeper: Sweeper,
    traffic: HomeTrafficPoller,
    router_poller: RouterPoller,
    keeper: HistoryKeeper,
    digest: DigestSender,
    dns: DnsSensor,
    blocker: Blocker,
    lists: ListFetcher,
    live_speed: LiveSampler,
    quality: QualityChecker,
    alerts: broadcast::Sender<NewDeviceAlert>,
    shutdown: CancellationToken,
}

impl App {
    /// Builds the server for a listener bound to `local_addr` and does the first poll, so the
    /// API has data from the very first request.
    #[allow(
        clippy::too_many_lines,
        reason = "the one place that wires every part of the server together"
    )]
    pub async fn new(
        local_addr: SocketAddr,
        config: ServerConfig,
        host: Host,
        store: Arc<Store>,
        shutdown: CancellationToken,
    ) -> Result<Self, ServerError> {
        if !local_addr.ip().is_loopback() {
            return Err(ServerError::NotLoopback(local_addr));
        }

        let (live_tx, live_rx) = watch::channel(Arc::new(LiveState::default()));
        let (events, _) = broadcast::channel::<Resource>(EVENT_BACKLOG);
        let refresh = Arc::new(Notify::new());
        let history_gate = Arc::new(tokio::sync::Mutex::new(0_u64));
        let settings = Arc::new(watch::channel(load_settings(&store).await).0);
        let (discovery_tx, discovery_rx) = mpsc::channel(UPDATE_BACKLOG);

        let alert_log = AlertLog::default();
        let feed = FeedLog::new(events.clone(), config.clock.clone());
        let router_handle = RouterHandle::new(host.service.is_some());
        let home = Arc::new(HomeNetwork::new(
            &host,
            Arc::clone(&store),
            config.clock.clone(),
        ));
        let context = Context {
            host: &host,
            store: &store,
            home: &home,
            settings: &settings,
            events: &events,
            alerts: &alert_log,
            feed: &feed,
            config: &config,
        };
        let (dns, dns_status, blocker, blocking) =
            name_server_and_blocker(&context, &live_rx).await;
        let (lists, lists_handle) = ListFetcher::new(
            &host,
            Arc::clone(&store),
            events.clone(),
            Arc::clone(&blocking.wake),
            &config,
        );
        let helpers = Helpers::new(
            &context,
            live_rx.clone(),
            discovery_tx,
            router_handle.clone(),
            Arc::clone(&history_gate),
        );
        let state = AppState {
            live: live_rx.clone(),
            events: events.clone(),
            store: Arc::clone(&store),
            settings: Arc::clone(&settings),
            refresh: Arc::clone(&refresh),
            history_gate: Arc::clone(&history_gate),
            clock: config.clock.clone(),
            time_zone: config.time_zone.clone(),
            started: Instant::now(),
            shutdown: shutdown.clone(),
            alerts: alert_log.clone(),
            service: host.service.clone(),
            dns_status,
            reader: Arc::clone(&host.reader),
            probe: Arc::clone(&host.probe),
            local_addr,
            blocking,
            lists: lists_handle,
            router: router_handle.clone(),
            live_speed: helpers.live_speed_handle.clone(),
            quality: helpers.quality_handle.clone(),
            feed: Arc::clone(&feed),
            home: Arc::clone(&home),
        };
        let router = build_router(
            state,
            local_addr,
            &config.allowed_origins,
            config.api_token.clone(),
        );

        let mut monitor = Monitor::new(
            Arc::clone(&host.reader),
            store,
            live_tx,
            events,
            refresh,
            history_gate,
            dns.tally(),
            feed,
            discovery_rx,
            helpers.announcer,
            config,
        );
        monitor.load_program_files().await;
        monitor.poll_now().await;

        Ok(Self {
            router,
            monitor,
            sweeper: helpers.sweeper,
            traffic: helpers.traffic,
            router_poller: helpers.router_poller,
            keeper: helpers.keeper,
            digest: helpers.digest,
            dns,
            blocker,
            lists,
            live_speed: helpers.live_speed,
            quality: helpers.quality,
            alerts: helpers.alerts,
            shutdown,
        })
    }

    /// A stream of alerts for devices that just joined the network. The desktop app shows
    /// them as notifications. Subscribe before calling [`App::serve`].
    pub fn new_device_alerts(&self) -> broadcast::Receiver<NewDeviceAlert> {
        self.alerts.subscribe()
    }

    /// The router, ready to serve or to be called directly in tests.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// Reads the operating system once and publishes any change. For tests.
    pub async fn poll_now(&mut self) {
        self.monitor.poll_now().await;
    }

    /// Runs one network search now if "Search my network" is on, then saves what it found and
    /// republishes. For tests: the real server searches in the background.
    pub async fn sweep_now(&mut self) {
        self.sweeper.sweep_once(&self.shutdown).await;
        self.monitor.apply_discovery_updates_now().await;
    }

    /// Reads the router's byte counters once, if search is on and the router shares them,
    /// then saves and republishes. For tests: the real server reads them in the background.
    pub async fn measure_traffic_now(&mut self) {
        self.traffic.measure_once().await;
        self.monitor.apply_discovery_updates_now().await;
    }

    /// Reads the connected router's list of devices once, then saves and republishes. For tests:
    /// the real server reads it in the background.
    pub async fn read_router_now(&mut self) {
        self.router_poller.poll_once().await;
        self.monitor.apply_discovery_updates_now().await;
    }

    /// Writes what was measured so far to the history now. For tests: the real server writes
    /// once a minute.
    pub async fn flush_history_now(&mut self) {
        self.monitor.flush_history().await;
    }

    /// Deletes history that is too old or too big now. For tests: the real server does it once
    /// an hour and when the number of days changes.
    pub async fn maintain_history_now(&mut self) {
        self.keeper.maintain_once().await;
    }

    /// Sends the weekly summary now if it is due: it is on, between 09:00 and 21:00, the
    /// desktop app is asking for alerts, and the week is not done. For tests: the real server
    /// checks every few minutes.
    pub async fn send_digest_now(&mut self) {
        self.digest.send_once().await;
    }

    /// Looks at the DNS sensor's switch and the network once, and opens or closes its ports to
    /// match. For tests: the real server does this in the background.
    pub async fn dns_sensor_now(&mut self) {
        self.dns.reconcile(&self.shutdown).await;
    }

    /// Counts a lookup as if the device at `client` had sent it to the DNS sensor. For tests: the
    /// real server counts what arrives on its ports, and a test only reaches them from this PC.
    pub fn count_lookup_now(&self, client: std::net::IpAddr, name: &str) {
        self.dns.count_lookup(client, name, false);
    }

    /// Like [`App::count_lookup_now`], for a lookup that a rule or a block list answered with "no".
    pub fn count_blocked_lookup_now(&self, client: std::net::IpAddr, name: &str) {
        self.dns.count_lookup(client, name, true);
    }

    /// Looks at the rules and the pause once, and makes what is blocked match them. For tests:
    /// the real server does this in the background.
    pub async fn blocking_now(&mut self) {
        self.blocker.tick().await;
    }

    /// Reads the speed of this PC once, as if `elapsed` had passed since the reading before.
    /// For tests: the real server reads it every two seconds.
    pub async fn sample_live_speed_now(&mut self, elapsed: std::time::Duration) {
        self.live_speed.sample_after(elapsed).await;
    }

    /// Sends one round of echo requests, if the check is on. For tests: the real server does it
    /// every few seconds.
    pub async fn check_quality_now(&mut self) {
        self.quality.check_once().await;
    }

    /// Writes the counts of the minute that is running to the history. For tests: the real
    /// server does it when the minute changes.
    pub async fn save_quality_now(&mut self) {
        self.quality.save_now().await;
    }

    /// Downloads the block lists that are switched on now, when they are due or with `force`.
    /// For tests: the real server looks at them in the background.
    pub async fn fetch_lists_now(&mut self, force: bool) {
        self.lists.look(force, &self.shutdown).await;
    }

    /// Serves until the shutdown token is cancelled, then stops the monitor and the sweeper.
    pub async fn serve(self, listener: TcpListener) -> Result<(), ServerError> {
        let Self {
            router,
            monitor,
            sweeper,
            traffic,
            router_poller,
            keeper,
            digest,
            dns,
            blocker,
            lists,
            live_speed,
            quality,
            alerts: _,
            shutdown,
        } = self;
        let monitor_task = tokio::spawn(monitor.run(shutdown.clone()));
        let sweeper_task = tokio::spawn(sweeper.run(shutdown.clone()));
        let traffic_task = tokio::spawn(traffic.run(shutdown.clone()));
        let router_task = tokio::spawn(router_poller.run(shutdown.clone()));
        let keeper_task = tokio::spawn(keeper.run(shutdown.clone()));
        let digest_task = tokio::spawn(digest.run(shutdown.clone()));
        let dns_task = tokio::spawn(dns.run(shutdown.clone()));
        let blocker_task = tokio::spawn(blocker.run(shutdown.clone()));
        let lists_task = tokio::spawn(lists.run(shutdown.clone()));
        let live_speed_task = tokio::spawn(live_speed.run(shutdown.clone()));
        let quality_task = tokio::spawn(quality.run(shutdown.clone()));

        // The address each request came from is how the service finds out who sent it (ADR-030).
        let result = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown.clone().cancelled_owned())
        .await;

        // Whatever ended the server, stop the background tasks too.
        shutdown.cancel();
        let _ = monitor_task.await;
        let _ = sweeper_task.await;
        let _ = traffic_task.await;
        let _ = router_task.await;
        let _ = keeper_task.await;
        let _ = digest_task.await;
        let _ = dns_task.await;
        let _ = blocker_task.await;
        let _ = lists_task.await;
        let _ = live_speed_task.await;
        let _ = quality_task.await;
        result.map_err(ServerError::from)
    }
}

/// The name server and the Blocker. They share the name filter, which the Blocker builds and the
/// name server asks (ADR-032).
async fn name_server_and_blocker(
    context: &Context<'_>,
    live: &watch::Receiver<Arc<LiveState>>,
) -> (
    DnsSensor,
    watch::Receiver<DnsSensorStatus>,
    Blocker,
    BlockingHandle,
) {
    let (filter_publisher, filter_link) = name_filter::channel();
    let (dns, dns_status) = DnsSensor::new(
        Arc::clone(&context.host.reader),
        context
            .host
            .service
            .as_ref()
            .map(|service| Arc::clone(&service.dns)),
        context.settings.subscribe(),
        context.events.clone(),
        context.alerts.clone(),
        filter_link.clone(),
        Arc::clone(context.feed),
        context.config,
    );
    let (blocker, blocking) = Blocker::launch(
        context
            .host
            .service
            .as_ref()
            .map(|service| Arc::clone(&service.blocker)),
        Arc::clone(context.store),
        context.events.clone(),
        context.alerts.clone(),
        Links {
            live: live.clone(),
            filter: filter_publisher,
            view: filter_link,
        },
        context.config,
    )
    .await;
    (dns, dns_status, blocker, blocking)
}

/// What the helper tasks are made from.
struct Context<'a> {
    host: &'a Host,
    store: &'a Arc<Store>,
    home: &'a Arc<HomeNetwork>,
    settings: &'a Arc<watch::Sender<Settings>>,
    events: &'a broadcast::Sender<Resource>,
    alerts: &'a AlertLog,
    feed: &'a Arc<FeedLog>,
    config: &'a ServerConfig,
}

/// The tasks that read the router's counters, search the network, trim the history, sample the
/// live speed, announce new devices and send the weekly summary.
struct Helpers {
    traffic: HomeTrafficPoller,
    router_poller: RouterPoller,
    sweeper: Sweeper,
    keeper: HistoryKeeper,
    digest: DigestSender,
    live_speed: LiveSampler,
    live_speed_handle: LiveSpeedHandle,
    quality: QualityChecker,
    quality_handle: QualityHandle,
    announcer: Announcer,
    alerts: broadcast::Sender<NewDeviceAlert>,
}

impl Helpers {
    fn new(
        context: &Context<'_>,
        live: watch::Receiver<Arc<LiveState>>,
        discovery: mpsc::Sender<crate::sweeper::DiscoveryUpdate>,
        router: RouterHandle,
        history_gate: Arc<tokio::sync::Mutex<u64>>,
    ) -> Self {
        let (wan_tx, wan_rx) = watch::channel(None);
        let traffic = HomeTrafficPoller::new(
            Arc::clone(&context.host.reader),
            Arc::clone(&context.host.probe),
            context.settings.subscribe(),
            wan_rx,
            discovery.clone(),
            context.config,
        );
        let router_poller = RouterPoller::new(
            context.host,
            Arc::clone(context.store),
            router,
            context.events.clone(),
            discovery.clone(),
            context.config,
        );
        let sweeper = Sweeper::new(
            Arc::clone(&context.host.reader),
            Arc::clone(&context.host.probe),
            context.settings.subscribe(),
            discovery,
            wan_tx,
            Arc::clone(context.home),
            context.config,
        );
        let keeper = HistoryKeeper::new(
            Arc::clone(context.store),
            context.settings.subscribe(),
            context.events.clone(),
            context.config,
        );
        let digest = DigestSender::new(
            Arc::clone(context.store),
            context.settings.subscribe(),
            live.clone(),
            context.alerts.clone(),
            context.config,
        );
        let (live_speed, live_speed_handle) = LiveSampler::new(
            Arc::clone(&context.host.reader),
            live,
            context.settings.subscribe(),
            context.config,
        );
        let (quality, quality_handle) = QualityChecker::new(
            context.host,
            Arc::clone(context.store),
            context.settings.subscribe(),
            context.events.clone(),
            history_gate,
            context.config,
        );
        let (alerts, _) = broadcast::channel::<NewDeviceAlert>(ALERT_BACKLOG);
        let announcer = Announcer::new(
            context.settings.subscribe(),
            alerts.clone(),
            context.alerts.clone(),
        );
        Self {
            traffic,
            router_poller,
            sweeper,
            keeper,
            digest,
            live_speed,
            live_speed_handle,
            quality,
            quality_handle,
            announcer,
            alerts,
        }
    }
}

/// Starts the server on `listener` (which must be on a loopback address) and runs until
/// `shutdown` is cancelled.
pub async fn run(
    listener: TcpListener,
    config: ServerConfig,
    host: Host,
    store: Arc<Store>,
    shutdown: CancellationToken,
) -> Result<(), ServerError> {
    let local_addr = listener.local_addr()?;
    let app = App::new(local_addr, config, host, store, shutdown).await?;
    tracing::info!(address = %local_addr, "API listening");
    app.serve(listener).await
}

/// Reads the saved settings. If that fails, search stays off: fail open (CLAUDE.md, section 2).
async fn load_settings(store: &Arc<Store>) -> Settings {
    match with_store(store, Store::settings).await {
        Ok(settings) => settings,
        Err(error) => {
            tracing::warn!(%error, "could not read settings; network search stays off");
            Settings::default()
        }
    }
}

fn build_router(
    state: AppState,
    local_addr: SocketAddr,
    allowed_origins: &[String],
    api_token: ApiToken,
) -> Router {
    let origins: Vec<HeaderValue> = allowed_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin.trim_end_matches('/')).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::PATCH, Method::POST, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
        .max_age(Duration::from_secs(600));

    routes::router()
        .with_state(state)
        // Innermost: the token. CORS sits outside it so a preflight, which has no credentials,
        // is answered before the token is checked (ADR-019).
        .layer(from_fn_with_state(api_token, require_token))
        .layer(cors)
        // Outermost: a bad Host or Origin is refused before anything else runs.
        .layer(from_fn_with_state(Guard::new(local_addr, allowed_origins), guard))
}
