//! `SpiderRed` desktop app.
//!
//! A Tauri window around the React UI. The backend (`spiderred-server`) runs inside this process
//! on a random loopback port, which the UI learns through the `api_base_url` command. Closing the
//! window hides it to the tray; "Quit" in the tray menu exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod backend;
mod tray;

use std::time::Duration;

use backend::Backend;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tracing_subscriber::EnvFilter;

/// Command-line flag used by the autostart entry: start hidden in the tray.
const START_MINIMIZED_FLAG: &str = "--minimized";

/// How long to wait for the backend to stop when the app quits.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Tells the UI where the backend listens, for example `http://127.0.0.1:51234`.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command state over by value"
)]
fn api_base_url(backend: tauri::State<'_, Backend>) -> String {
    backend.base_url().to_owned()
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
        .invoke_handler(tauri::generate_handler![api_base_url])
        .setup(|app| {
            app.manage(backend::start(app.handle())?);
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
