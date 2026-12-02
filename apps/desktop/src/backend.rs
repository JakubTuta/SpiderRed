//! Starts the `SpiderRed` backend inside the desktop app.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use spiderred_server::{ApiToken, App, NewDeviceAlert, ServerConfig};
use spiderred_store::Store;
use spiderred_winnet::WinNetSource;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::net::TcpListener;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

/// Origin of the Vite dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://localhost:5173";

/// Handle to the running backend, kept in Tauri's managed state.
pub(crate) struct Backend {
    base_url: String,
    token: ApiToken,
    shutdown: CancellationToken,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Backend {
    /// Address of the API, for example `http://127.0.0.1:51234`.
    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The token every request to the API must carry (ADR-019).
    pub(crate) fn token(&self) -> &ApiToken {
        &self.token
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

    let token = ApiToken::generate().context("could not make an API token")?;
    let mut config = ServerConfig::new(token.clone());
    if cfg!(debug_assertions) {
        config.allowed_origins.push(DEV_ORIGIN.to_owned());
    }

    let shutdown = CancellationToken::new();
    let task = tauri::async_runtime::spawn({
        let shutdown = shutdown.clone();
        let handle = app.clone();
        async move {
            let local_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let source = Arc::new(WinNetSource::new());
            let server = match App::new(local_addr, config, source, store, shutdown.clone()).await {
                Ok(server) => server,
                Err(error) => {
                    tracing::error!(%error, "the backend could not start");
                    return;
                }
            };
            // Subscribe before serving, so no alert is missed.
            tauri::async_runtime::spawn(show_alerts(
                handle,
                server.new_device_alerts(),
                shutdown.clone(),
            ));
            tracing::info!(address = %local_addr, "API listening");
            if let Err(error) = server.serve(listener).await {
                tracing::error!(%error, "the backend stopped with an error");
            }
        }
    });

    Ok(Backend {
        base_url: format!("http://127.0.0.1:{port}"),
        token,
        shutdown,
        task: Mutex::new(Some(task)),
    })
}

/// Shows a Windows notification for every alert about a device that just joined, until the
/// backend stops. Whether alerts are wanted is decided by the backend (the setting), not here.
async fn show_alerts(
    app: AppHandle,
    mut alerts: Receiver<NewDeviceAlert>,
    shutdown: CancellationToken,
) {
    let mut warned = false;
    loop {
        let alert = tokio::select! {
            () = shutdown.cancelled() => break,
            received = alerts.recv() => match received {
                Ok(alert) => alert,
                // Alerts are rare. Missing some is not worth more than carrying on.
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
        };
        let Some(text) = alert.toast_text() else {
            continue;
        };
        let shown = app
            .notification()
            .builder()
            .title(text.title)
            .body(text.body)
            .show();
        if let Err(error) = shown
            && !warned
        {
            // Say it once: a notification that cannot be shown will keep failing.
            warned = true;
            tracing::warn!(%error, "could not show a notification");
        }
    }
}
