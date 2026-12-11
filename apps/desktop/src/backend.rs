//! Where the `SpiderRed` backend runs: as the Windows Service when it is installed, otherwise
//! inside this app (ADR-020).
//!
//! An installed service that does not answer is not replaced. A second backend would open a
//! second database, and the person would see their device names and history disappear. The app
//! reports [`HelperStopped`] and asks again on the next request, until the service answers.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use spiderred_core::api::HelperStatus;
use spiderred_core::host::Host;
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

/// The service is installed but does not answer. Windows restarts it after a crash; a service
/// that someone stopped by hand stays stopped.
#[derive(Debug)]
pub(crate) struct HelperStopped;

impl fmt::Display for HelperStopped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the SpiderRed service is installed but does not answer")
    }
}

impl std::error::Error for HelperStopped {}

/// What this PC offers the app: the service and the network. Tests replace it.
pub(crate) trait Environment: Send + Sync + 'static {
    /// Whether this build looks for the service at all.
    fn uses_service(&self) -> bool;
    /// The service, if it is running and answering.
    async fn find_service(&self) -> Option<Connection>;
    /// Whether the service is installed, running or not.
    async fn service_installed(&self) -> bool;
    /// What the in-process backend reads the network with. It runs as the signed-in user, so it
    /// has no part that only the service has.
    fn host(&self) -> Host;
}

/// The real PC.
pub(crate) struct Pc;

impl Environment for Pc {
    fn uses_service(&self) -> bool {
        !cfg!(debug_assertions) || std::env::var(USE_SERVICE_VARIABLE).is_ok_and(|v| v == "1")
    }

    async fn find_service(&self) -> Option<Connection> {
        connect::find_service().await
    }

    async fn service_installed(&self) -> bool {
        // A Windows call, so it stays off the async threads. When Windows cannot be asked, the
        // service counts as installed: starting a second backend is the worse mistake.
        tokio::task::spawn_blocking(|| spiderred_winnet::service::is_installed().unwrap_or(true))
            .await
            .unwrap_or(true)
    }

    fn host(&self) -> Host {
        Host::in_process(Arc::new(WinNetSource::new()))
    }
}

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
pub(crate) struct Backend<E: Environment = Pc> {
    environment: E,
    /// Where the in-process backend keeps its database.
    data_dir: PathBuf,
    current: Mutex<Current>,
    /// Cancelled when the app quits. Stops the in-process backend and the alert watcher.
    shutdown: CancellationToken,
}

impl Backend {
    /// Uses the service when it is installed (always in release builds, in debug builds only when
    /// `SPIDERRED_USE_SERVICE=1`), otherwise starts a backend inside the app.
    pub(crate) async fn start(app: &AppHandle) -> anyhow::Result<Self> {
        let data_dir = app
            .path()
            .app_local_data_dir()
            .context("could not find the folder for SpiderRed's data")?;
        Self::new(Pc, data_dir).await
    }
}

impl<E: Environment> Backend<E> {
    async fn new(environment: E, data_dir: PathBuf) -> anyhow::Result<Self> {
        let shutdown = CancellationToken::new();
        let service = environment.uses_service()
            && (environment.find_service().await.is_some()
                || environment.service_installed().await);
        let current = if service {
            tracing::info!("using the SpiderRed service");
            Current::Service
        } else {
            tracing::info!("the SpiderRed service is not installed; running inside the app");
            Current::InProcess(
                start_in_process(&data_dir, environment.host(), shutdown.clone()).await?,
            )
        };
        Ok(Self {
            environment,
            data_dir,
            current: Mutex::new(current),
            shutdown,
        })
    }

    /// How to reach the backend right now.
    ///
    /// With the service, the answer is [`HelperStopped`] while it does not answer, and the next
    /// call looks again, so the app is back on the same data when the service is. The app starts
    /// its own backend only when the service is gone altogether (uninstalled while the app ran),
    /// and keeps it until it quits.
    pub(crate) async fn connection(&self) -> anyhow::Result<Connection> {
        if let Current::InProcess(running) = &*self.current.lock().await {
            return Ok(running.connection.clone());
        }
        if let Some(connection) = self.environment.find_service().await {
            return Ok(connection);
        }
        if self.environment.service_installed().await {
            return Err(HelperStopped.into());
        }

        tracing::warn!("the SpiderRed service was removed; running inside the app");
        let mut current = self.current.lock().await;
        if let Current::InProcess(running) = &*current {
            return Ok(running.connection.clone());
        }
        let running = start_in_process(
            &self.data_dir,
            self.environment.host(),
            self.shutdown.clone(),
        )
        .await?;
        let connection = running.connection.clone();
        *current = Current::InProcess(running);
        Ok(connection)
    }

    /// Whether the backend can be reached now.
    pub(crate) async fn status(&self) -> HelperStatus {
        match self.connection().await {
            Ok(_) => HelperStatus::Running,
            Err(_) => HelperStatus::Stopped,
        }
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

/// Opens the database, binds a random loopback port and starts serving.
async fn start_in_process(
    data_dir: &std::path::Path,
    host: Host,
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
    let server = App::new(local_addr, config, host, Arc::new(store), shutdown)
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use spiderred_core::fake::FakeNetSource;

    use super::*;

    /// A PC where the tests decide what the service does.
    struct FakePc {
        uses_service: bool,
        service: std::sync::Mutex<Option<Connection>>,
        installed: std::sync::atomic::AtomicBool,
    }

    impl FakePc {
        fn new(uses_service: bool, service: Option<Connection>, installed: bool) -> Self {
            Self {
                uses_service,
                service: std::sync::Mutex::new(service),
                installed: installed.into(),
            }
        }

        fn set_service(&self, service: Option<Connection>) {
            *self.service.lock().unwrap() = service;
        }

        fn set_installed(&self, installed: bool) {
            self.installed.store(installed, Ordering::SeqCst);
        }
    }

    impl Environment for Arc<FakePc> {
        fn uses_service(&self) -> bool {
            self.uses_service
        }

        fn find_service(&self) -> impl Future<Output = Option<Connection>> {
            std::future::ready(self.service.lock().unwrap().clone())
        }

        fn service_installed(&self) -> impl Future<Output = bool> {
            std::future::ready(self.installed.load(Ordering::SeqCst))
        }

        fn host(&self) -> Host {
            Host::in_process(Arc::new(FakeNetSource::new()))
        }
    }

    fn connection(port: u16) -> Connection {
        Connection {
            port,
            token: ApiToken::generate().unwrap(),
        }
    }

    /// A folder of its own for one test, removed when it ends.
    struct DataDir(PathBuf);

    impl DataDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "spiderred-backend-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ));
            // Windows reuses process ids, and a database that was still open when an earlier run
            // ended stops `Drop` from removing its folder. Start from an empty folder, or a
            // leftover `spiderred.db` fails the tests that expect no database.
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn has_database(&self) -> bool {
            self.0.join("spiderred.db").exists()
        }
    }

    impl Drop for DataDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn backend(pc: &Arc<FakePc>, dir: &DataDir) -> Backend<Arc<FakePc>> {
        Backend::new(Arc::clone(pc), dir.0.clone()).await.unwrap()
    }

    fn is_helper_stopped(error: &anyhow::Error) -> bool {
        error.downcast_ref::<HelperStopped>().is_some()
    }

    #[tokio::test]
    async fn runs_inside_the_app_when_the_service_is_not_installed() {
        let pc = Arc::new(FakePc::new(true, None, false));
        let dir = DataDir::new();
        let backend = backend(&pc, &dir).await;

        let connection = backend.connection().await.unwrap();

        let answer = connect::get(&connection, "/api/v1/health", Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(answer.status, 200);
        assert!(dir.has_database());
        assert_eq!(backend.status().await, HelperStatus::Running);
        backend.shutdown_token().cancel();
    }

    #[tokio::test]
    async fn ignores_the_service_when_the_build_does_not_use_it() {
        let pc = Arc::new(FakePc::new(false, Some(connection(4120)), true));
        let dir = DataDir::new();
        let backend = backend(&pc, &dir).await;

        assert_ne!(backend.connection().await.unwrap().port, 4120);
        assert!(dir.has_database());
        backend.shutdown_token().cancel();
    }

    #[tokio::test]
    async fn waits_for_an_installed_service_that_is_not_up_yet() {
        // The service starts a little after sign-in: the app must not open its own database.
        let pc = Arc::new(FakePc::new(true, None, true));
        let dir = DataDir::new();
        let backend = backend(&pc, &dir).await;

        let error = backend.connection().await.unwrap_err();
        assert!(is_helper_stopped(&error), "{error:#}");
        assert_eq!(backend.status().await, HelperStatus::Stopped);
        assert!(!dir.has_database());

        pc.set_service(Some(connection(4120)));
        assert_eq!(backend.connection().await.unwrap().port, 4120);
        assert_eq!(backend.status().await, HelperStatus::Running);
        assert!(!dir.has_database());
    }

    #[tokio::test]
    async fn goes_back_to_the_service_when_it_answers_again() {
        let pc = Arc::new(FakePc::new(true, Some(connection(4120)), true));
        let dir = DataDir::new();
        let backend = backend(&pc, &dir).await;
        assert_eq!(backend.connection().await.unwrap().port, 4120);

        // It crashes, and stays down longer than the old three tries of 1.5 s.
        pc.set_service(None);
        for _ in 0..5 {
            let error = backend.connection().await.unwrap_err();
            assert!(is_helper_stopped(&error), "{error:#}");
        }

        // Windows restarts it on another port.
        pc.set_service(Some(connection(4555)));
        assert_eq!(backend.connection().await.unwrap().port, 4555);
        assert!(!dir.has_database(), "a second database was opened");
    }

    #[tokio::test]
    async fn runs_inside_the_app_when_the_service_is_removed_while_the_app_runs() {
        let pc = Arc::new(FakePc::new(true, Some(connection(4120)), true));
        let dir = DataDir::new();
        let backend = backend(&pc, &dir).await;

        pc.set_service(None);
        pc.set_installed(false);
        let first = backend.connection().await.unwrap();
        assert!(dir.has_database());

        // It keeps that backend, and does not start another one for every question.
        let second = backend.connection().await.unwrap();
        assert_eq!(first.port, second.port);
        backend.shutdown_token().cancel();
    }
}
