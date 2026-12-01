//! Starts the `SpiderRed` backend inside the desktop app.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use spiderred_server::ServerConfig;
use spiderred_store::Store;
use spiderred_winnet::WinNetSource;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// Origin of the Vite dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://localhost:5173";

/// Handle to the running backend, kept in Tauri's managed state.
pub(crate) struct Backend {
    base_url: String,
    shutdown: CancellationToken,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Backend {
    /// Address of the API, for example `http://127.0.0.1:51234`.
    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Asks the backend to stop and waits up to `grace` for it to finish.
    pub(crate) fn stop(&self, grace: Duration) {
        self.shutdown.cancel();
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            let waited = tauri::async_runtime::block_on(tokio::time::timeout(grace, task));
            if waited.is_err() {
                tracing::warn!("the backend did not stop in time");
            }
        }
    }
}

/// Opens the database, binds a random loopback port and starts serving.
pub(crate) fn start(app: &AppHandle) -> anyhow::Result<Backend> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .context("could not find the folder for SpiderRed's data")?;
    let db_path = data_dir.join("spiderred.db");
    tracing::info!(path = %db_path.display(), "opening database");
    let store = Arc::new(Store::open(&db_path).context("could not open the database")?);

    let listener = tauri::async_runtime::block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
        .context("could not open a local port for the backend")?;
    let port = listener
        .local_addr()
        .context("could not read the backend port")?
        .port();

    let mut config = ServerConfig::default();
    if cfg!(debug_assertions) {
        config.allowed_origins.push(DEV_ORIGIN.to_owned());
    }

    let shutdown = CancellationToken::new();
    let task = tauri::async_runtime::spawn({
        let shutdown = shutdown.clone();
        async move {
            let source = Arc::new(WinNetSource::new());
            if let Err(error) =
                spiderred_server::run(listener, config, source, store, shutdown).await
            {
                tracing::error!(%error, "the backend stopped with an error");
            }
        }
    });

    Ok(Backend {
        base_url: format!("http://127.0.0.1:{port}"),
        shutdown,
        task: Mutex::new(Some(task)),
    })
}
