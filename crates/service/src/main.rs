//! `SpiderRed` backend as a standalone console program.
//!
//! Used for browser development (`bun run dev:server`) and for tests. In milestone M2 this
//! becomes a Windows Service. The desktop app runs the same server in-process instead.
//!
//! It writes `endpoint.json` (port and API token, ADR-019) next to the database while it runs.
#![forbid(unsafe_code)]

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use clap::Parser;
use spiderred_core::net_source::NetSource;
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint, ServerConfig};
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

/// Port used by default, so the web dev server knows where to find the backend.
const DEFAULT_PORT: u16 = 47_821;

/// Origin of the Vite dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://localhost:5173";

/// Command-line options.
#[derive(Parser)]
#[command(version, about = "SpiderRed backend (listens on 127.0.0.1 only)")]
struct Args {
    /// Port to listen on.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Database file. Defaults to `%LOCALAPPDATA%\SpiderRed\spiderred.db`.
    #[arg(long)]
    db: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let db_path = args.db.unwrap_or_else(default_db_path);
    tracing::info!(path = %db_path.display(), "opening database");
    let store = Arc::new(Store::open(&db_path).context("could not open the database")?);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port))
        .await
        .with_context(|| {
            format!(
                "could not listen on 127.0.0.1:{} (is it already in use?)",
                args.port
            )
        })?;

    let token = ApiToken::generate().context("could not make an API token")?;
    let endpoint = Endpoint {
        port: args.port,
        token: token.clone(),
    };
    let endpoint_path = db_path.with_file_name(ENDPOINT_FILE);
    std::fs::write(&endpoint_path, endpoint.to_json())
        .with_context(|| format!("could not write {}", endpoint_path.display()))?;
    tracing::info!(path = %endpoint_path.display(), "wrote the endpoint file");

    let mut config = ServerConfig::new(token);
    if cfg!(debug_assertions) {
        config.allowed_origins.push(DEV_ORIGIN.to_owned());
    }

    let shutdown = CancellationToken::new();
    let on_ctrl_c = shutdown.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("stopping");
            on_ctrl_c.cancel();
        }
    });

    let result = spiderred_server::run(listener, config, net_source()?, store, shutdown).await;
    // The token belongs to this run only. Leaving the file behind would point at a dead port.
    if let Err(error) = std::fs::remove_file(&endpoint_path) {
        tracing::warn!(%error, "could not remove the endpoint file");
    }
    result?;
    Ok(())
}

fn default_db_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(
        || PathBuf::from("spiderred.db"),
        |dir| PathBuf::from(dir).join("SpiderRed").join("spiderred.db"),
    )
}

#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same signature as the non-Windows version"
)]
fn net_source() -> anyhow::Result<Arc<dyn NetSource>> {
    Ok(Arc::new(spiderred_winnet::WinNetSource::new()))
}

#[cfg(not(windows))]
fn net_source() -> anyhow::Result<Arc<dyn NetSource>> {
    anyhow::bail!("SpiderRed supports Windows only")
}
