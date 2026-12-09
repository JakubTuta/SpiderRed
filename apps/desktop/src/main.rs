//! `SpiderRed` desktop app.
//!
//! A Tauri window around the React UI. The backend (`spiderred-server`) is the Windows Service
//! when it is installed. Otherwise it runs inside this process (ADR-020). Either way the UI
//! learns where it listens through the `api_connection` command, together with the API token
//! (ADR-019). Closing the window hides it to the tray; "Quit" in the tray menu exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod alerts;
mod backend;
mod block_lists;
mod blocking;
mod connect;
mod tray;
mod updates;

use std::time::Duration;

use backend::{Backend, HelperStopped};
use block_lists::BlockLists;
use spiderred_core::api::{BlockListRefresh, DesktopConnection, HelperStatus, UpdateStatus};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tracing_subscriber::EnvFilter;
use updates::Updates;

/// Command-line flag used by the autostart entry: start hidden in the tray.
const START_MINIMIZED_FLAG: &str = "--minimized";

/// How long to wait for the backend to stop when the app quits.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Tells the UI where the backend listens and which token it needs.
#[tauri::command]
async fn api_connection(backend: tauri::State<'_, Backend>) -> Result<DesktopConnection, String> {
    let connection = backend.connection().await.map_err(|error| {
        // The service being down is normal for a few seconds, so it is not an error here.
        if error.downcast_ref::<HelperStopped>().is_some() {
            tracing::debug!("the SpiderRed service does not answer");
        } else {
            tracing::error!(error = %format!("{error:#}"), "no backend to connect to");
        }
        "SpiderRed's background service is not answering.".to_owned()
    })?;
    Ok(DesktopConnection {
        base_url: connection.base_url(),
        token: connection.token.as_str().to_owned(),
    })
}

/// Whether the backend answers. The window asks every few seconds, to say so when the service
/// stopped and to reload when it is back.
#[tauri::command]
async fn helper_status(backend: tauri::State<'_, Backend>) -> Result<HelperStatus, String> {
    Ok(backend.status().await)
}

/// What the app knows about newer versions (ADR-028).
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "Tauri gives a command its `State` by value"
)]
fn update_status(updates: tauri::State<'_, Updates>) -> UpdateStatus {
    updates.status()
}

/// Looks for a newer version now, because the user pressed **Check now**.
#[tauri::command]
async fn check_for_update(app: AppHandle) -> UpdateStatus {
    updates::look_now(&app, false).await
}

/// Downloads and starts the installer of the newer version, because the user pressed
/// **Install**. The app closes when the installer runs.
#[tauri::command]
async fn install_update(app: AppHandle) -> UpdateStatus {
    updates::install_now(&app).await
}

/// What the app knows about downloading the block lists (ADR-033).
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "Tauri gives a command its `State` by value"
)]
fn block_list_status(lists: tauri::State<'_, BlockLists>) -> BlockListRefresh {
    lists.status()
}

/// Looks at the lists that are switched on now, because the user pressed **Update now** (with
/// `force`: every list is downloaded again) or just switched a list on (without it: only the
/// lists that have no copy or whose copy is a week old).
#[tauri::command]
async fn refresh_block_lists(app: AppHandle, force: bool) -> BlockListRefresh {
    block_lists::refresh(&app, force).await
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
        // Looking for new versions (ADR-028). The window cannot call the plugin itself: the
        // capability grants none of its commands. Only the commands below reach it.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            api_connection,
            helper_status,
            update_status,
            check_for_update,
            install_update,
            block_list_status,
            refresh_block_lists
        ])
        .setup(|app| {
            let backend = tauri::async_runtime::block_on(Backend::start(app.handle()))?;
            alerts::watch(app.handle().clone(), backend.shutdown_token());
            app.manage(Updates::default());
            updates::watch(app.handle().clone(), backend.shutdown_token());
            app.manage(BlockLists::default());
            block_lists::watch(app.handle().clone(), backend.shutdown_token());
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
