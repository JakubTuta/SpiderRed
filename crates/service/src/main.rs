//! `SpiderRed` backend as a program of its own.
//!
//! Without a command it runs in the console, for browser development (`bun run dev:server`)
//! and for tests. As `spiderred-service.exe service` it is the Windows Service that Windows
//! starts (ADR-020). `install`, `uninstall`, `stop` and `move-data` are what the installer calls.
//!
//! Either way it writes `endpoint.json` (port and API token, ADR-019) while it runs. The
//! desktop app runs the same server in-process when the service is not there.
#![forbid(unsafe_code)]

mod console;
#[cfg(windows)]
mod legacy;
mod log_file;
#[cfg(windows)]
mod service_mode;

use clap::{Parser, Subcommand};
use spiderred_core::host::Host;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

/// Origin of the Vite dev server, allowed in debug builds only.
const DEV_ORIGIN: &str = "http://localhost:5173";

/// Command-line options.
#[derive(Parser)]
#[command(version, about = "SpiderRed backend (listens on 127.0.0.1 only)")]
struct Args {
    /// Port to listen on in the console. The service picks a free one.
    #[arg(long, default_value_t = console::DEFAULT_PORT, global = true)]
    port: u16,
    /// Database file. Defaults to `%LOCALAPPDATA%\SpiderRed\spiderred.db` in the console.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

/// What to do. Without one the backend runs in the console.
#[derive(Subcommand)]
enum Command {
    /// Run as the Windows Service. Windows starts this; do not run it by hand.
    Service,
    /// Register the Windows Service and start it. Needs administrator rights.
    Install,
    /// Stop the Windows Service and remove it. Needs administrator rights.
    Uninstall,
    /// Stop the Windows Service if it is running. Needs administrator rights.
    Stop,
    /// Move the data of an earlier version from a folder into this install. The installer calls
    /// this before it starts the service.
    MoveData {
        /// The folder that holds the earlier version's `spiderred.db`.
        from: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    match args.command {
        None => console::run(args.port, args.db),
        Some(command) => {
            // The service writes to a file instead (it has no console).
            if !matches!(command, Command::Service) {
                log_to_console();
            }
            run_command(&command)
        }
    }
}

/// Sends the log to the console. `RUST_LOG` changes the level.
fn log_to_console() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
}

#[cfg(windows)]
fn run_command(command: &Command) -> anyhow::Result<()> {
    match command {
        Command::Service => service_mode::run(),
        Command::Install => service_mode::install(),
        Command::Uninstall => service_mode::uninstall(),
        Command::Stop => service_mode::stop(),
        Command::MoveData { from } => service_mode::move_data(from),
    }
}

#[cfg(not(windows))]
fn run_command(_command: &Command) -> anyhow::Result<()> {
    anyhow::bail!("the Windows Service only exists on Windows")
}

/// A backend that runs as the signed-in user, for `bun run dev:server`: it can look and nothing
/// else.
#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same signature as the non-Windows version"
)]
fn console_host() -> anyhow::Result<Host> {
    Ok(Host::in_process(std::sync::Arc::new(
        spiderred_winnet::WinNetSource::new(),
    )))
}

#[cfg(not(windows))]
fn console_host() -> anyhow::Result<Host> {
    anyhow::bail!("SpiderRed supports Windows only")
}
