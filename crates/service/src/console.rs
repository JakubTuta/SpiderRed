//! The backend in a console window, for development.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint, ServerConfig};
use spiderred_store::Store;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::{DEV_ORIGIN, console_host};

/// Port used by default, so the web dev server knows where to find the backend.
pub(crate) const DEFAULT_PORT: u16 = 47_821;

/// Runs until Ctrl-C.
pub(crate) fn run(port: u16, db: Option<PathBuf>) -> anyhow::Result<()> {
    crate::log_to_console();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("could not start the async runtime")?;
    runtime.block_on(serve(port, db.unwrap_or_else(default_db_path)))
}

async fn serve(port: u16, db_path: PathBuf) -> anyhow::Result<()> {
    tracing::info!(path = %db_path.display(), "opening database");
    let store = Arc::new(Store::open(&db_path).context("could not open the database")?);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| format!("could not listen on 127.0.0.1:{port} (is it already in use?)"))?;

    let token = ApiToken::generate().context("could not make an API token")?;
    let endpoint = Endpoint {
        port,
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

    let result = spiderred_server::run(listener, config, console_host()?, store, shutdown).await;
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
