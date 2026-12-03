//! Pausing and resuming blocking from the tray menu (ADR-030).
//!
//! The window is the main place for blocking, but a pause is what a person wants when
//! something at home stops working, and then the window may be hidden. The request is the same
//! one the window sends, so the service decides whether this person may.

use std::time::Duration;

use spiderred_core::lan::http::JsonMethod;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::backend::Backend;
use crate::connect;

/// How long the service gets to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

/// What the tray menu can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Pause blocking for an hour.
    PauseForAnHour,
    /// End the pause.
    Resume,
}

impl Choice {
    fn body(self) -> &'static str {
        match self {
            Self::PauseForAnHour => r#"{"pause":"oneHour"}"#,
            Self::Resume => r#"{"pause":"resume"}"#,
        }
    }
}

/// Asks the service to pause or resume blocking, and tells the person what came of it with a
/// Windows notification.
pub(crate) async fn change(app: &AppHandle, choice: Choice) {
    let status = match app.state::<Backend>().connection().await {
        Ok(connection) => connect::send(
            &connection,
            JsonMethod::Patch,
            "/api/v1/blocking",
            choice.body(),
            ANSWER_WITHIN,
        )
        .await
        .map(|answer| answer.status),
        Err(_) => None,
    };
    let shown = app
        .notification()
        .builder()
        .title("SpiderRed")
        .body(outcome_text(choice, status))
        .show();
    if let Err(error) = shown {
        tracing::warn!(%error, "could not show a notification");
    }
}

/// What to tell the person. `status` is the HTTP status of the answer, `None` when there was
/// none.
fn outcome_text(choice: Choice, status: Option<u16>) -> &'static str {
    match (status, choice) {
        (Some(200), Choice::PauseForAnHour) => "Blocking is paused for 1 hour.",
        (Some(200), Choice::Resume) => "Blocking is on.",
        (Some(403), _) => "Only a Windows administrator can change blocking.",
        (Some(422), _) => "Blocking needs SpiderRed's background helper, and it is not running.",
        (None, _) => "SpiderRed's background service is not answering.",
        (Some(_), _) => "Blocking could not be changed. Please try again.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_happened_in_plain_words() {
        assert_eq!(
            outcome_text(Choice::PauseForAnHour, Some(200)),
            "Blocking is paused for 1 hour."
        );
        assert_eq!(outcome_text(Choice::Resume, Some(200)), "Blocking is on.");
        assert_eq!(
            outcome_text(Choice::Resume, Some(403)),
            "Only a Windows administrator can change blocking."
        );
        assert!(outcome_text(Choice::Resume, Some(422)).contains("background helper"));
        assert!(outcome_text(Choice::Resume, None).contains("not answering"));
        assert!(outcome_text(Choice::Resume, Some(500)).contains("try again"));
    }

    #[test]
    fn sends_the_words_the_api_knows() {
        assert_eq!(Choice::PauseForAnHour.body(), r#"{"pause":"oneHour"}"#);
        assert_eq!(Choice::Resume.body(), r#"{"pause":"resume"}"#);
    }
}
