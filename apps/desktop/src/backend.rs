//! Where the `SpiderRed` backend runs: as the Windows Service when it is there, otherwise inside
//! this app (ADR-020).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use spiderred_server::{ApiToken, App, ServerConfig};
use spiderred_store::Store;
use spiderred_winnet::WinNetSource;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::connect::{self, Connection};

/// Origin of the Vite dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://localhost:5173";

/// Set this to `1` to make a debug build use the installed service. Release builds always try.
const USE_SERVICE_VARIABLE: &str = "SPIDERRED_USE_SERVICE";

/// How often a service that stopped answering is asked again before the app gives up on it.
const SERVICE_RETRIES: u32 = 3;

/// How long to wait between those questions. A service that crashed comes back within seconds.
const SERVICE_RETRY_PAUSE: Duration = Duration::from_millis(1500);

/// Which backend the app talks to.
enum Current {
    /// The Windows Service. Its address changes whenever it restarts, so it is looked up again
    /// each time.
    Service,
    /// A backend started inside this app. It stays until the app quits.
    InProcess(Running),
}

/// A backend running inside this app.
struct Running {
    connection: Connection,
    task: JoinHandle<()>,
}

/// The backend this app uses, kept in Tauri's managed state.
pub(crate) struct Backend {
    /// Where the in-process backend keeps its database.
    data_dir: PathBuf,
    current: Mutex<Current>,
    /// Cancelled when the app quits. Stops the in-process backend and the alert watcher.
    shutdown: CancellationToken,
}

impl Backend {
    /// Uses the service if it answers (always in release builds, in debug builds only when
    /// `SPIDERRED_USE_SERVICE=1`), otherwise starts a backend inside the app.
    pub(crate) async fn start(app: &AppHandle) -> anyhow::Result<Self> {
        let data_dir = app
            .path()
            .app_local_data_dir()
            .context("could not find the folder for SpiderRed's data")?;
        let shutdown = CancellationToken::new();

        let current = if let Some(connection) = find_service_if_wanted().await {
            tracing::info!(port = connection.port, "using the SpiderRed service");
            Current::Service
        } else {
            tracing::info!("the SpiderRed service is not available; running inside the app");
            Current::InProcess(start_in_process(&data_dir, shutdown.clone()).await?)
        };
        Ok(Self {
            data_dir,
            current: Mutex::new(current),
            shutdown,
        })
    }

    /// How to reach the backend right now.
    ///
    /// When the service stopped answering it gets a few seconds to come back (Windows restarts
    /// it after a crash). If it does not, the app starts its own backend and keeps it until it
    /// quits (fail open: the app works, only what needs the service is missing).
    pub(crate) async fn connection(&self) -> anyhow::Result<Connection> {
        let mut current = self.current.lock().await;
        let service = match &*current {
            Current::InProcess(running) => return Ok(running.connection.clone()),
            Current::Service => {
                let mut found = None;
                for attempt in 0..SERVICE_RETRIES {
                    if attempt > 0 {
                        tokio::time::sleep(SERVICE_RETRY_PAUSE).await;
                    }
                    found = connect::find_service().await;
                    if found.is_some() {
                        break;
                    }
                }
                found
            }
        };
        if let Some(connection) = service {
            return Ok(connection);
        }
        tracing::warn!("the SpiderRed service stopped answering; running inside the app");
        let running = start_in_process(&self.data_dir, self.shutdown.clone()).await?;
        let connection = running.connection.clone();
        *current = Current::InProcess(running);
        Ok(connection)
    }

    /// Cancelled when the app quits.
    pub(crate) fn shutdown_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Stops what the app started and waits up to `grace` for it. The service is left running.
    pub(crate) fn stop(&self, grace: Duration) {
        self.shutdown.cancel();
        tauri::async_runtime::block_on(async {
            let mut current = self.current.lock().await;
            if let Current::InProcess(running) = &mut *current
                && tokio::time::timeout(grace, &mut running.task)
                    .await
                    .is_err()
            {
                tracing::warn!("the backend did not stop in time");
            }
        });
    }
}

async fn find_service_if_wanted() -> Option<Connection> {
    let wanted =
        !cfg!(debug_assertions) || std::env::var(USE_SERVICE_VARIABLE).is_ok_and(|v| v == "1");
    if wanted {
        connect::find_service().await
    } else {
        None
    }
}

/// Opens the database, binds a random loopback port and starts serving.
async fn start_in_process(
    data_dir: &std::path::Path,
    shutdown: CancellationToken,
) -> anyhow::Result<Running> {
    let db_path = data_dir.join("spiderred.db");
    tracing::info!(path = %db_path.display(), "opening database");
    let store = tokio::task::spawn_blocking(move || Store::open(&db_path))
        .await
        .context("the database task failed")?
        .context("could not open the database")?;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("could not open a local port for the backend")?;
    let port = listener
        .local_addr()
        .context("could not read the backend port")?
        .port();

    let token = ApiToken::generate().context("could not make an API token")?;
    let mut config = ServerConfig::new(token.clone());
    if cfg!(debug_assertions) {
        config.allowed_origins.push(DEV_ORIGIN.to_owned());
    }

    let local_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let source = Arc::new(WinNetSource::new());
    let server = App::new(local_addr, config, source, Arc::new(store), shutdown)
        .await
        .context("the backend could not start")?;
    let task = tauri::async_runtime::spawn(async move {
        tracing::info!(address = %local_addr, "API listening");
        if let Err(error) = server.serve(listener).await {
            tracing::error!(%error, "the backend stopped with an error");
        }
    });
    Ok(Running {
        connection: Connection { port, token },
        task,
    })
}
