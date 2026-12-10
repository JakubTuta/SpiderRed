//! The tray icon: left click shows the window. The menu has "Show", how blocking is doing, the
//! one blocking action that applies right now, and "Quit". A watcher keeps the menu and the
//! tooltip in step with the backend.

use std::sync::Mutex;
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{BlockingState, BlockingStatus};
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::backend::Backend;
use crate::blocking::{self, Choice};
use crate::connect;
use crate::show_main_window;

const SHOW_ID: &str = "show";
const STATUS_ID: &str = "blocking-status";
const TOGGLE_ID: &str = "toggle-blocking";
const QUIT_ID: &str = "quit";

/// How often the backend is asked how blocking is doing.
const REFRESH_EVERY: Duration = Duration::from_secs(10);

/// How long one question may take.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

/// What the tray says about blocking: one status line, and the one thing the menu can do.
#[derive(Debug, Clone, PartialEq, Eq)]
struct View {
    /// How blocking is doing, in the menu and the tooltip.
    status: String,
    /// What pressing the action does. `None` when nothing applies or this person may not change it.
    action: Option<Choice>,
}

impl View {
    /// The text of the action item. It stays, greyed out, when there is no action.
    fn action_label(&self) -> &'static str {
        match self.action {
            Some(Choice::PauseForAnHour) | None => "Pause blocking for 1 hour",
            Some(Choice::Resume) => "Switch blocking on",
        }
    }

    fn tooltip(&self) -> String {
        format!("SpiderRed. {}.", self.status)
    }
}

/// What to show for `status`, `None` when the backend did not answer.
fn view_of(status: Option<&BlockingStatus>, now: Timestamp) -> View {
    let Some(status) = status else {
        return View {
            status: "SpiderRed's background service is not answering".to_owned(),
            action: None,
        };
    };
    let (text, action) = match status.state {
        BlockingState::NeedsService => (
            "Blocking needs SpiderRed's background helper".to_owned(),
            None,
        ),
        BlockingState::NotWorking => ("Blocking is not working right now".to_owned(), None),
        BlockingState::On => ("Blocking is on".to_owned(), Some(Choice::PauseForAnHour)),
        BlockingState::Paused => {
            let minutes = status
                .paused_until
                .map(|until| (until.as_second() - now.as_second() + 59) / 60)
                .filter(|minutes| *minutes > 0);
            let text = match minutes {
                Some(1) => "Blocking is paused for 1 more minute".to_owned(),
                Some(minutes) => format!("Blocking is paused for {minutes} more minutes"),
                None => "Blocking is paused".to_owned(),
            };
            (text, Some(Choice::Resume))
        }
    };
    View {
        status: text,
        // Only a Windows administrator may change blocking, so only they are offered the action.
        action: action.filter(|_| status.can_change),
    }
}

/// The menu parts that change while the app runs.
struct TrayParts {
    tray: TrayIcon,
    status: MenuItem<Wry>,
    action: MenuItem<Wry>,
    /// What the action item does right now, and what the tray showed last.
    shown: Mutex<Option<View>>,
}

/// Adds the tray icon to the system tray and starts keeping it up to date.
pub(crate) fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id(SHOW_ID, "Show SpiderRed").build(app)?;
    let status = MenuItemBuilder::with_id(STATUS_ID, "Blocking")
        .enabled(false)
        .build(app)?;
    let action = MenuItemBuilder::with_id(TOGGLE_ID, "Pause blocking for 1 hour")
        .enabled(false)
        .build(app)?;
    let quit = MenuItemBuilder::with_id(QUIT_ID, "Quit").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&show, &status, &action, &quit])
        .build()?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("SpiderRed")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW_ID => show_main_window(app),
            TOGGLE_ID => change_blocking(app),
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
    let tray = tray.build(app)?;
    app.manage(TrayParts {
        tray,
        status,
        action,
        shown: Mutex::new(None),
    });

    let app = app.clone();
    let shutdown = app.state::<Backend>().shutdown_token();
    tauri::async_runtime::spawn(async move {
        loop {
            refresh(&app).await;
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(REFRESH_EVERY) => {}
            }
        }
    });
    Ok(())
}

/// Asks the backend how blocking is doing and shows it, when it changed.
async fn refresh(app: &AppHandle) {
    let status = fetch(app).await;
    let view = view_of(status.as_ref(), Timestamp::now());
    let parts = app.state::<TrayParts>();
    let Ok(mut shown) = parts.shown.lock() else {
        return;
    };
    if shown.as_ref() == Some(&view) {
        return;
    }
    let applied = parts.status.set_text(&view.status).and(
        parts
            .action
            .set_text(view.action_label())
            .and(parts.action.set_enabled(view.action.is_some()))
            .and(parts.tray.set_tooltip(Some(view.tooltip()))),
    );
    match applied {
        Ok(()) => *shown = Some(view),
        Err(error) => tracing::warn!(%error, "could not update the tray menu"),
    }
}

/// How blocking is doing. `None` when the backend did not answer.
async fn fetch(app: &AppHandle) -> Option<BlockingStatus> {
    let connection = app.state::<Backend>().connection().await.ok()?;
    let answer = connect::get(&connection, "/api/v1/blocking", ANSWER_WITHIN).await?;
    if answer.status != 200 {
        return None;
    }
    serde_json::from_slice(&answer.body).ok()
}

/// Does what the action item says, without holding up the menu.
fn change_blocking(app: &AppHandle) {
    let choice = app
        .state::<TrayParts>()
        .shown
        .lock()
        .ok()
        .and_then(|shown| shown.as_ref().and_then(|view| view.action));
    let Some(choice) = choice else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        blocking::change(&app, choice).await;
        refresh(&app).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: BlockingState, can_change: bool) -> BlockingStatus {
        BlockingStatus {
            state,
            can_change,
            paused_until: None,
            pause_reason: None,
            blocked_programs: 0,
            blocked_devices: 0,
            name_rules_waiting: false,
            last_change_id: None,
        }
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_000_000).expect("a valid time")
    }

    #[test]
    fn offers_to_pause_while_blocking_is_on() {
        let view = view_of(Some(&status(BlockingState::On, true)), now());
        assert_eq!(view.status, "Blocking is on");
        assert_eq!(view.action, Some(Choice::PauseForAnHour));
        assert_eq!(view.action_label(), "Pause blocking for 1 hour");
    }

    #[test]
    fn offers_to_switch_on_while_paused_and_says_for_how_long() {
        let mut paused = status(BlockingState::Paused, true);
        paused.paused_until = Some(now() + jiff::SignedDuration::from_secs(41 * 60 + 5));
        let view = view_of(Some(&paused), now());
        assert_eq!(view.status, "Blocking is paused for 42 more minutes");
        assert_eq!(view.action, Some(Choice::Resume));
        assert_eq!(view.action_label(), "Switch blocking on");
    }

    #[test]
    fn says_one_minute_in_the_singular_and_nothing_for_a_pause_without_an_end() {
        let mut paused = status(BlockingState::Paused, true);
        paused.paused_until = Some(now() + jiff::SignedDuration::from_secs(30));
        assert_eq!(
            view_of(Some(&paused), now()).status,
            "Blocking is paused for 1 more minute"
        );
        paused.paused_until = None;
        assert_eq!(view_of(Some(&paused), now()).status, "Blocking is paused");
        paused.paused_until = Some(now() - jiff::SignedDuration::from_secs(5));
        assert_eq!(view_of(Some(&paused), now()).status, "Blocking is paused");
    }

    #[test]
    fn offers_nothing_to_a_person_who_may_not_change_blocking() {
        let view = view_of(Some(&status(BlockingState::On, false)), now());
        assert_eq!(view.status, "Blocking is on");
        assert_eq!(view.action, None);
        let paused = view_of(Some(&status(BlockingState::Paused, false)), now());
        assert_eq!(paused.action, None);
    }

    #[test]
    fn offers_nothing_when_blocking_cannot_work() {
        let needs = view_of(Some(&status(BlockingState::NeedsService, true)), now());
        assert!(needs.status.contains("background helper"));
        assert_eq!(needs.action, None);
        let broken = view_of(Some(&status(BlockingState::NotWorking, true)), now());
        assert!(broken.status.contains("not working"));
        assert_eq!(broken.action, None);
    }

    #[test]
    fn says_so_when_the_backend_does_not_answer() {
        let view = view_of(None, now());
        assert!(view.status.contains("not answering"));
        assert_eq!(view.action, None);
        assert_eq!(
            view.tooltip(),
            "SpiderRed. SpiderRed's background service is not answering."
        );
    }
}
