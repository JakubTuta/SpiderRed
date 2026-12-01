use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::middleware::from_fn_with_state;
use spiderred_core::live::{LiveState, Resource};
use spiderred_core::net_source::NetSource;
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::{ServerConfig, ServerError};
use crate::monitor::Monitor;
use crate::routes;
use crate::security::{Guard, guard};
use crate::state::AppState;

/// Capacity of the change-notification channel. A client that falls further behind gets `resync`.
const EVENT_BACKLOG: usize = 64;

/// A prepared server: router plus monitor, not yet listening.
///
/// Most code should call [`run`]. Tests use this type to drive the router directly.
pub struct App {
    router: Router,
    monitor: Monitor,
    shutdown: CancellationToken,
}

impl App {
    /// Builds the server for a listener bound to `local_addr` and does the first poll, so the
    /// API has data from the very first request.
    pub async fn new(
        local_addr: SocketAddr,
        config: ServerConfig,
        source: Arc<dyn NetSource>,
        store: Arc<Store>,
        shutdown: CancellationToken,
    ) -> Result<Self, ServerError> {
        if !local_addr.ip().is_loopback() {
            return Err(ServerError::NotLoopback(local_addr));
        }

        let (live_tx, live_rx) = watch::channel(Arc::new(LiveState::default()));
        let (events, _) = broadcast::channel::<Resource>(EVENT_BACKLOG);
        let refresh = Arc::new(Notify::new());

        let state = AppState {
            live: live_rx,
            events: events.clone(),
            store: Arc::clone(&store),
            refresh: Arc::clone(&refresh),
            started: Instant::now(),
            shutdown: shutdown.clone(),
        };
        let router = build_router(state, local_addr, &config.allowed_origins);

        let mut monitor = Monitor::new(source, store, live_tx, events, refresh, config);
        monitor.poll_now().await;

        Ok(Self {
            router,
            monitor,
            shutdown,
        })
    }

    /// The router, ready to serve or to be called directly in tests.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// Reads the operating system once and publishes any change. For tests.
    pub async fn poll_now(&mut self) {
        self.monitor.poll_now().await;
    }

    /// Serves until the shutdown token is cancelled, then stops the monitor.
    pub async fn serve(self, listener: TcpListener) -> Result<(), ServerError> {
        let Self {
            router,
            monitor,
            shutdown,
        } = self;
        let monitor_task = tokio::spawn(monitor.run(shutdown.clone()));

        let result = axum::serve(listener, router)
            .with_graceful_shutdown(shutdown.clone().cancelled_owned())
            .await;

        // Whatever ended the server, stop the monitor too.
        shutdown.cancel();
        let _ = monitor_task.await;
        result.map_err(ServerError::from)
    }
}

/// Starts the server on `listener` (which must be on a loopback address) and runs until
/// `shutdown` is cancelled.
pub async fn run(
    listener: TcpListener,
    config: ServerConfig,
    source: Arc<dyn NetSource>,
    store: Arc<Store>,
    shutdown: CancellationToken,
) -> Result<(), ServerError> {
    let local_addr = listener.local_addr()?;
    let app = App::new(local_addr, config, source, store, shutdown).await?;
    tracing::info!(address = %local_addr, "API listening");
    app.serve(listener).await
}

fn build_router(state: AppState, local_addr: SocketAddr, allowed_origins: &[String]) -> Router {
    let origins: Vec<HeaderValue> = allowed_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin.trim_end_matches('/')).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::PATCH])
        .allow_headers([header::CONTENT_TYPE])
        .max_age(Duration::from_secs(600));

    routes::router()
        .with_state(state)
        .layer(cors)
        // Outermost: a bad Host or Origin is refused before anything else runs.
        .layer(from_fn_with_state(Guard::new(local_addr, allowed_origins), guard))
}
