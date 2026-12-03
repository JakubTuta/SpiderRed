//! The tray icon: left click shows the window. The menu offers "Show", a way to pause blocking
//! and switch it on again, and "Quit".

use tauri::AppHandle;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::blocking::{self, Choice};
use crate::show_main_window;

const SHOW_ID: &str = "show";
const PAUSE_ID: &str = "pause-blocking";
const RESUME_ID: &str = "resume-blocking";
const QUIT_ID: &str = "quit";

/// Adds the tray icon to the system tray.
pub(crate) fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id(SHOW_ID, "Show SpiderRed").build(app)?;
    let pause = MenuItemBuilder::with_id(PAUSE_ID, "Pause blocking for 1 hour").build(app)?;
    let resume = MenuItemBuilder::with_id(RESUME_ID, "Switch blocking on").build(app)?;
    let quit = MenuItemBuilder::with_id(QUIT_ID, "Quit").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&show, &pause, &resume, &quit])
        .build()?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("SpiderRed")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW_ID => show_main_window(app),
            PAUSE_ID => change_blocking(app, Choice::PauseForAnHour),
            RESUME_ID => change_blocking(app, Choice::Resume),
            QUIT_ID => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Asks the service to pause or resume blocking, without holding up the menu.
fn change_blocking(app: &AppHandle, choice: Choice) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        blocking::change(&app, choice).await;
    });
}
