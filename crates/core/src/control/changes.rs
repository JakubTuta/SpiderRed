//! The list of changes and how to undo one (ADR-030): what each change says in plain words, and
//! what undoing it means.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::api::{CreateRuleRequest, PauseChoice, RuleAction, RuleMode, RuleSubject, RuleTiming};

/// A rule as it was, enough to make it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSnapshot {
    /// The id the rule had. A rule that comes back gets its id back.
    pub id: i64,
    /// What it was about.
    pub subject: RuleSubject,
    /// What it did.
    pub action: RuleAction,
    /// Whether it acted or only watched.
    pub mode: RuleMode,
    /// When it applied.
    pub timing: RuleTiming,
    /// Whether it was switched on.
    pub enabled: bool,
    /// When it was made.
    pub created_at: Timestamp,
}

/// What undoing a change does. Kept with the change, as JSON text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "undo",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UndoAction {
    /// The rule was made: remove it.
    RemoveRule {
        /// Its id.
        id: i64,
    },
    /// The rule was removed: make it again.
    RestoreRule {
        /// What it was.
        rule: RuleSnapshot,
    },
    /// A block list was switched or changed: put its old choices back.
    RestoreList {
        /// The list's id.
        id: String,
        /// Whether it was switched on.
        enabled: bool,
        /// Whether it only watched.
        watch_only: bool,
    },
    /// The rule was edited: put the old values back.
    RestoreFields {
        /// Its id.
        id: i64,
        /// Whether it was switched on.
        enabled: bool,
        /// Whether it acted or only watched.
        mode: RuleMode,
        /// When it applied.
        timing: RuleTiming,
    },
}

/// A rule's subject in a few words: the program, the first website and how many more, or the
/// internet of a device. A website rule for one device adds the device's name.
pub fn subject_label(subject: &RuleSubject, device_name: Option<&str>) -> String {
    match subject {
        RuleSubject::Program { program } => program.clone(),
        RuleSubject::Device { .. } => match device_name {
            Some(device) => format!("{device}'s internet"),
            None => "a device's internet".to_owned(),
        },
        RuleSubject::Websites { names, .. } => {
            let first = names.first().map_or("websites", String::as_str);
            let mut label = match names.len() {
                0 | 1 => first.to_owned(),
                more => format!("{first} and {} more", more - 1),
            };
            if let Some(device) = device_name {
                label.push_str(" for ");
                label.push_str(device);
            }
            label
        }
    }
}

/// The words for a rule that was made.
pub fn created(request: &CreateRuleRequest, label: &str) -> String {
    let mut text = match (request.action, request.mode) {
        (RuleAction::Allow, _) => format!("Always allow {label}."),
        (RuleAction::Block, RuleMode::Enforce) => format!("Blocked {label}."),
        (RuleAction::Block, RuleMode::WatchOnly) => {
            format!("Started watching {label}. Nothing is blocked yet.")
        }
    };
    match request.timing {
        RuleTiming::Always => {}
        RuleTiming::Until { .. } => text.push_str(" For a limited time."),
        RuleTiming::Weekly { .. } => text.push_str(" On a schedule."),
    }
    text
}

/// The words for a rule that was removed.
pub fn removed(label: &str) -> String {
    format!("Removed the rule for {label}.")
}

/// The words for a rule that was edited in more than one way at once.
pub fn edited(label: &str) -> String {
    format!("Changed the rule for {label}.")
}

/// The words for a rule that was switched on or off.
pub fn switched(enabled: bool, label: &str) -> String {
    if enabled {
        format!("Switched the rule for {label} on.")
    } else {
        format!("Switched the rule for {label} off.")
    }
}

/// The words for a rule that now acts, or only watches.
pub fn mode_set(mode: RuleMode, label: &str) -> String {
    match mode {
        RuleMode::Enforce => format!("Now blocking {label} for real."),
        RuleMode::WatchOnly => format!("Now only watching {label}. Nothing is stopped."),
    }
}

/// The words for a rule whose times changed.
pub fn timing_set(label: &str) -> String {
    format!("Changed when the rule for {label} applies.")
}

/// The words for the rules of one device that moved to another when the two were combined into
/// one device. It cannot be undone.
pub fn rules_moved(from: &str, to: &str) -> String {
    format!("Moved the rules of {from} to {to}, because they are the same device.")
}

/// The words for a block list that was switched on or off.
pub fn list_switched(enabled: bool, title: &str) -> String {
    if enabled {
        format!("Switched on the list {title}.")
    } else {
        format!("Switched off the list {title}.")
    }
}

/// The words for a block list that now blocks for real, or only watches.
pub fn list_mode_set(watch_only: bool, title: &str) -> String {
    if watch_only {
        format!("The list {title} now only watches. Nothing is stopped.")
    } else {
        format!("The list {title} now blocks for real.")
    }
}

/// The words for a block list that was switched and changed in mode at once.
pub fn list_edited(title: &str) -> String {
    format!("Changed the list {title}.")
}

/// The words for a pause.
pub fn paused(choice: PauseChoice) -> String {
    match choice {
        PauseChoice::FifteenMinutes => "Paused blocking for 15 minutes.".to_owned(),
        PauseChoice::OneHour => "Paused blocking for 1 hour.".to_owned(),
        PauseChoice::UntilResumed | PauseChoice::Resume => {
            "Paused blocking until you switch it on again.".to_owned()
        }
    }
}

/// The words for the end of a pause.
pub const fn resumed() -> &'static str {
    "Switched blocking on again."
}

/// The words for blocking that started paused after the helper stopped twice without warning.
pub const fn paused_after_crashes() -> &'static str {
    "Blocking started paused, because SpiderRed stopped without warning twice in a short time. Switch it on when you are ready."
}

/// The words for an undo.
pub fn undone(text: &str) -> String {
    format!("Undid: {text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: RuleAction, mode: RuleMode, timing: RuleTiming) -> CreateRuleRequest {
        CreateRuleRequest {
            subject: RuleSubject::Program {
                program: "chrome".to_owned(),
            },
            action,
            mode,
            timing,
        }
    }

    fn weekly() -> RuleTiming {
        RuleTiming::Weekly {
            days: 1,
            start_minute: 0,
            end_minute: 60,
        }
    }

    #[test]
    fn names_a_program_and_a_group_of_websites() {
        let program = RuleSubject::Program {
            program: "chrome".to_owned(),
        };
        assert_eq!(subject_label(&program, None), "chrome");
        let sites = RuleSubject::Websites {
            names: vec!["a.com".to_owned(), "b.com".to_owned(), "c.com".to_owned()],
            device_id: Some(4),
        };
        assert_eq!(subject_label(&sites, None), "a.com and 2 more");
        assert_eq!(
            subject_label(&sites, Some("Kitchen TV")),
            "a.com and 2 more for Kitchen TV"
        );
        let one = RuleSubject::Websites {
            names: vec!["a.com".to_owned()],
            device_id: None,
        };
        assert_eq!(subject_label(&one, None), "a.com");
    }

    #[test]
    fn names_the_internet_of_a_device() {
        let device = RuleSubject::Device { device_id: 4 };
        assert_eq!(subject_label(&device, Some("Tablet")), "Tablet's internet");
        assert_eq!(subject_label(&device, None), "a device's internet");
    }

    #[test]
    fn says_what_a_new_rule_does() {
        let block = request(RuleAction::Block, RuleMode::Enforce, RuleTiming::Always);
        assert_eq!(created(&block, "chrome"), "Blocked chrome.");
        let watch = request(RuleAction::Block, RuleMode::WatchOnly, RuleTiming::Always);
        assert_eq!(
            created(&watch, "chrome"),
            "Started watching chrome. Nothing is blocked yet."
        );
        let allow = request(RuleAction::Allow, RuleMode::Enforce, RuleTiming::Always);
        assert_eq!(created(&allow, "a.com"), "Always allow a.com.");
        let timed = request(RuleAction::Block, RuleMode::Enforce, weekly());
        assert_eq!(created(&timed, "chrome"), "Blocked chrome. On a schedule.");
    }

    #[test]
    fn keeps_every_sentence_short_and_calm() {
        let block = request(RuleAction::Block, RuleMode::Enforce, weekly());
        let texts = [
            created(
                &block,
                "a-long-program-name and 7 more for the Living Room TV",
            ),
            removed("chrome"),
            edited("chrome"),
            switched(true, "chrome"),
            switched(false, "chrome"),
            mode_set(RuleMode::Enforce, "chrome"),
            mode_set(RuleMode::WatchOnly, "chrome"),
            timing_set("chrome"),
            rules_moved("Anna phone", "Anna phone (private address)"),
            list_switched(true, "Ads and trackers, light (HaGeZi)"),
            list_switched(false, "Ads and trackers, light (HaGeZi)"),
            list_mode_set(true, "Ads and trackers, light (HaGeZi)"),
            list_mode_set(false, "Ads and trackers, light (HaGeZi)"),
            list_edited("Ads and trackers, light (HaGeZi)"),
            paused(PauseChoice::FifteenMinutes),
            paused(PauseChoice::OneHour),
            paused(PauseChoice::UntilResumed),
            resumed().to_owned(),
            paused_after_crashes().to_owned(),
            undone("Blocked chrome."),
        ];
        for text in texts {
            assert!(text.len() <= 160, "{text}");
            for word in [
                "threat",
                "attack",
                "dangerous",
                "malware",
                "error",
                "failed",
            ] {
                assert!(!text.to_lowercase().contains(word), "{text}");
            }
        }
    }

    #[test]
    fn keeps_what_an_undo_needs_as_text_and_reads_it_back() {
        let actions = [
            UndoAction::RemoveRule { id: 7 },
            UndoAction::RestoreRule {
                rule: RuleSnapshot {
                    id: 7,
                    subject: RuleSubject::Websites {
                        names: vec!["a.com".to_owned()],
                        device_id: Some(2),
                    },
                    action: RuleAction::Block,
                    mode: RuleMode::WatchOnly,
                    timing: weekly(),
                    enabled: false,
                    created_at: "2026-12-03T10:00:00Z".parse().unwrap(),
                },
            },
            UndoAction::RestoreFields {
                id: 7,
                enabled: true,
                mode: RuleMode::Enforce,
                timing: RuleTiming::Always,
            },
            UndoAction::RestoreList {
                id: "stevenblack".to_owned(),
                enabled: false,
                watch_only: true,
            },
        ];
        for action in actions {
            let text = serde_json::to_string(&action).unwrap();
            let back: UndoAction = serde_json::from_str(&text).unwrap();
            assert_eq!(back, action, "{text}");
        }
    }

    #[test]
    fn writes_the_undo_with_a_name_for_the_kind() {
        let text = serde_json::to_string(&UndoAction::RemoveRule { id: 7 }).unwrap();
        assert_eq!(text, r#"{"undo":"removeRule","id":7}"#);
        let list = UndoAction::RestoreList {
            id: "a".to_owned(),
            enabled: true,
            watch_only: false,
        };
        assert_eq!(
            serde_json::to_string(&list).unwrap(),
            r#"{"undo":"restoreList","id":"a","enabled":true,"watchOnly":false}"#
        );
    }
}
