//! `SpiderRed` desktop app.
//!
//! A Tauri window around the React UI. The backend (`spiderred-server`) is the Windows Service
//! when it is installed and answering. Otherwise it runs inside this process (ADR-020). Either
//! way the UI learns where it listens through the `api_connection` command, together with the
//! API token (ADR-019). Closing the
//! window hides it to the tray; "Quit" in the tray menu exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod alerts;
mod backend;
mod connect;
mod tray;

use std::time::Duration;

use backend::Backend;
use serde::Serialize;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tracing_subscriber::EnvFilter;

/// Command-line flag used by the autostart entry: start hidden in the tray.
const START_MINIMIZED_FLAG: &str = "--minimized";

/// How long to wait for the backend to stop when the app quits.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// How the UI reaches the backend.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApiConnection {
    /// Where the backend listens, for example `http://127.0.0.1:51234`.
    base_url: String,
    /// The token every request must carry (ADR-019).
    token: String,
}

/// Tells the UI where the backend listens and which token it needs.
#[tauri::command]
async fn api_connection(backend: tauri::State<'_, Backend>) -> Result<ApiConnection, String> {
    let connection = backend.connection().await.map_err(|error| {
        tracing::error!(error = %format!("{error:#}"), "no backend to connect to");
        "SpiderRed's background service is not answering.".to_owned()
    })?;
    Ok(ApiConnection {
        base_url: connection.base_url(),
        token: connection.token.as_str().to_owned(),
    })
}

/// Brings the main window to the front, showing it if it was hidden in the tray.
pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let app = tauri::Builder::default()
        // A second launch focuses the running app instead of starting another backend.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        // Windows notifications for new devices. Only Rust code shows them.
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![api_connection])
        .setup(|app| {
            let backend = tauri::async_runtime::block_on(Backend::start(app.handle()))?;
            alerts::watch(app.handle().clone(), backend.shutdown_token());
            app.manage(backend);
            tray::create(app.handle())?;
            // Started by Windows at sign-in: stay in the tray instead of opening the window.
            if !std::env::args().any(|arg| arg == START_MINIMIZED_FLAG) {
                show_main_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The close button hides the window; the app keeps watching from the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())?;

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<Backend>().stop(SHUTDOWN_GRACE);
        }
    });
    Ok(())
}
