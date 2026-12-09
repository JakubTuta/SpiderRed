//! The Windows Service (ADR-020): its work, and the commands that install and remove it.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use spiderred_core::host::Host;
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint, ServerConfig, data_dir_beside};
use spiderred_store::Store;
use spiderred_winnet::files::{
    Readers, check_install_is_locked, create_private_folder, is_trusted_folder, write_file,
};
use spiderred_winnet::service::{self, StopSignal};
use spiderred_winnet::{WinHttpFetch, WinNetSource};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

use crate::DEV_ORIGIN;
use crate::log_file::RotatingLog;

/// The log is moved aside when it passes this many bytes, at start and while running.
const LOG_LIMIT: u64 = 5 * 1024 * 1024;

/// Registers the service and starts it. Only from a folder that the system and administrators
/// alone can change: the service runs as the system, so whoever can replace its program file
/// gets the system.
pub(crate) fn install() -> anyhow::Result<()> {
    let executable = std::env::current_exe().context("could not find this program")?;
    require_locked_install(&executable)?;
    service::install(&executable).context("could not install the service")?;
    tracing::info!("the service is installed and started");
    Ok(())
}

/// Stops the service and removes it.
pub(crate) fn uninstall() -> anyhow::Result<()> {
    service::uninstall().context("could not remove the service")?;
    tracing::info!("the service is removed");
    // The DNS sensor's firewall rules (ADR-027). A failure here must not undo the uninstall.
    if let Err(error) = spiderred_winnet::remove_dns_firewall_rules() {
        tracing::warn!(%error, "could not remove the firewall rules of the DNS sensor");
    }
    Ok(())
}

/// Refuses a program file or folder that other accounts could change. A debug build, which is
/// never shipped, runs from the build folder that its developer can change, so it skips this.
fn require_locked_install(executable: &Path) -> anyhow::Result<()> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    check_install_is_locked(executable)
        .context("the install folder can be changed by other accounts, so the service does not run")
}

/// Stops the service.
pub(crate) fn stop() -> anyhow::Result<()> {
    service::stop().context("could not stop the service")?;
    tracing::info!("the service is stopped");
    Ok(())
}

/// Hands this process to Windows, which runs [`work`] as the service.
pub(crate) fn run() -> anyhow::Result<()> {
    service::run(Box::new(|stop| {
        work(stop).map_err(|error| format!("{error:#}"))
    }))
    .context("could not start as a service (Windows starts this command by itself)")
}

/// The service's whole life, until Windows asks it to stop.
fn work(stop: StopSignal) -> anyhow::Result<()> {
    let executable = std::env::current_exe().context("could not find this program")?;
    // Checked at every start, not only at install: the service never runs from a program file
    // that others could have replaced.
    require_locked_install(&executable)?;
    let data_dir = data_dir_beside(&executable).context("could not find the data folder")?;
    create_private_folder(&data_dir).context("could not prepare the data folder")?;
    start_logging(&data_dir)?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "the service is starting"
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("could not start the async runtime")?;
    let result = runtime.block_on(serve(&data_dir, stop));
    // A download that is still under way must not keep the service from stopping.
    runtime.shutdown_timeout(Duration::from_secs(5));
    match &result {
        Ok(()) => tracing::info!("the service stopped"),
        Err(error) => tracing::error!(error = %format!("{error:#}"), "the service failed"),
    }
    result
}

/// Moves the data of an earlier version from `from` into the data folder of this install, unless
/// this install already has a database or `from` is not a folder that the system, an
/// administrator or the current account owns (any user may have made a folder in
/// `%ProgramData%`, and the service reads what it finds as the system). The installer calls this
/// before the service starts. A failure is only reported: the service then starts with an empty
/// database and the old data stays where it was.
pub(crate) fn move_data(from: &Path) -> anyhow::Result<()> {
    let executable = std::env::current_exe().context("could not find this program")?;
    let data_dir = data_dir_beside(&executable).context("could not find the data folder")?;
    create_private_folder(&data_dir).context("could not prepare the data folder")?;
    let trusted = |folder: &Path| is_trusted_folder(folder).unwrap_or(false);
    if crate::legacy::move_data(from, &data_dir, trusted)
        .context("could not move the data of an earlier version")?
    {
        tracing::info!("moved the data of an earlier version into the install folder");
    }
    Ok(())
}

async fn serve(data_dir: &Path, stop: StopSignal) -> anyhow::Result<()> {
    let db_path = data_dir.join("spiderred.db");
    // Opening runs the migrations, which can take a while on a large database.
    let store = tokio::task::spawn_blocking(move || Store::open(&db_path))
        .await
        .context("the database task failed")?
        .context("could not open the database")?;
    let store = Arc::new(store);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("could not open a local port")?;
    let port = listener
        .local_addr()
        .context("could not read the local port")?
        .port();

    let token = ApiToken::generate().context("could not make an API token")?;
    let endpoint = Endpoint {
        port,
        token: token.clone(),
    };
    let endpoint_path = data_dir.join(ENDPOINT_FILE);
    write_file(
        &endpoint_path,
        endpoint.to_json().as_bytes(),
        Readers::SignedInUsers,
    )
    .context("could not write the endpoint file")?;

    // Only the service has the rights for the name server, program blocks, sealed secrets, the
    // check of who calls and the download of block lists (ADR-020).
    let host = Host::service(Arc::new(WinNetSource::new())).with_list_fetch(Arc::new(WinHttpFetch));
    let mut config = ServerConfig::new(token);
    if cfg!(debug_assertions) {
        config.allowed_origins.push(DEV_ORIGIN.to_owned());
    }

    // Windows asks for a stop on its own thread. Turn that into the shutdown token.
    let shutdown = CancellationToken::new();
    let on_stop = shutdown.clone();
    std::thread::spawn(move || {
        stop.wait();
        on_stop.cancel();
    });

    let result = spiderred_server::run(listener, config, host, store, shutdown).await;
    if let Err(error) = std::fs::remove_file(&endpoint_path) {
        tracing::warn!(%error, "could not remove the endpoint file");
    }
    result?;
    Ok(())
}

/// A service has no console, so everything it says goes to `logs\service.log`.
fn start_logging(data_dir: &Path) -> anyhow::Result<()> {
    let logs = data_dir.join("logs");
    create_private_folder(&logs).context("could not prepare the log folder")?;
    let path = logs.join("service.log");
    let file = RotatingLog::open(&path, LOG_LIMIT)
        .with_context(|| format!("could not open {}", path.display()))?;
    // A second start in the same process (tests) finds a logger already set. That is fine.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        .try_init();
    Ok(())
}
