//! Checking and cleaning up a rule that a person asks for (ADR-030).

use jiff::Timestamp;

use super::limits::{
    MAX_DEVICE_RULES, MAX_NAMES_PER_RULE, MAX_PROGRAM_NAME_CHARS, MAX_PROGRAM_RULES, MAX_RULES,
};
use super::protection::{ProtectionReason, is_never_blocked, protection};
use super::timing::{self, TimingError};
use crate::api::{CreateRuleRequest, RuleAction, RuleSubject};
use crate::public_suffix::is_public_suffix;

/// Why a rule cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// The program name is empty, too long or has characters a file name cannot have.
    ProgramName,
    /// The program must never be blocked.
    Protected(ProtectionReason),
    /// A rule for websites with no website in it.
    NoNames,
    /// More than [`MAX_NAMES_PER_RULE`] names.
    TooManyNames,
    /// This text is not a website name.
    InvalidName(String),
    /// A name that many websites share, such as `co.uk`.
    PublicSuffix(String),
    /// SpiderRed never blocks this name.
    NeverBlocked(String),
    /// Programs cannot be allowed, only blocked.
    AllowForProgram,
    /// A whole device cannot be allowed, only blocked. To let one website through for a device,
    /// make an allow rule for websites.
    AllowForDevice,
    /// The timing is wrong.
    Timing(TimingError),
    /// [`MAX_RULES`] rules exist already.
    TooManyRules,
    /// [`MAX_PROGRAM_RULES`] program rules exist already.
    TooManyProgramRules,
    /// [`MAX_DEVICE_RULES`] device rules exist already.
    TooManyDeviceRules,
    /// There is a rule for this program already.
    ProgramHasRule,
    /// There is a rule for this device already.
    DeviceHasRule,
}

impl RuleError {
    /// What to tell the person, in plain words.
    pub fn detail(&self) -> String {
        match self {
            Self::ProgramName => "Type the name of a program, like chrome.".to_owned(),
            Self::Protected(reason) => reason.explanation().to_owned(),
            Self::NoNames => "Add at least one website.".to_owned(),
            Self::TooManyNames => {
                format!("A rule can have up to {MAX_NAMES_PER_RULE} websites. Make a second rule for the rest.")
            }
            Self::InvalidName(_) => {
                "That is not a website name. Use a name like example.com, with letters, numbers and dashes.".to_owned()
            }
            Self::PublicSuffix(_) => {
                "That name is shared by many websites, so SpiderRed will not use it on its own. Use the name of one website, like example.co.uk.".to_owned()
            }
            Self::NeverBlocked(_) => {
                "SpiderRed never blocks this name, because Windows or SpiderRed needs it to work.".to_owned()
            }
            Self::AllowForProgram => "A program can be blocked, but not allowed.".to_owned(),
            Self::AllowForDevice => {
                "A device can be blocked, but not allowed. To let a website through for it, always allow that website."
                    .to_owned()
            }
            Self::Timing(error) => error.to_string(),
            Self::TooManyRules => {
                format!("There are {MAX_RULES} rules already. Remove one first.")
            }
            Self::TooManyProgramRules => {
                format!("There are {MAX_PROGRAM_RULES} rules for programs already. Remove one first.")
            }
            Self::TooManyDeviceRules => {
                format!("There are {MAX_DEVICE_RULES} rules for devices already. Remove one first.")
            }
            Self::ProgramHasRule => {
                "This program has a rule already. Change that rule instead.".to_owned()
            }
            Self::DeviceHasRule => {
                "This device has a rule already. Change that rule instead.".to_owned()
            }
        }
    }
}

impl From<TimingError> for RuleError {
    fn from(error: TimingError) -> Self {
        Self::Timing(error)
    }
}

/// How many rules there are, to see whether there is room for one more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuleCounts {
    /// All rules.
    pub total: usize,
    /// Rules about programs.
    pub programs: usize,
    /// Rules about a whole device.
    pub devices: usize,
}

/// Checks that one more rule about `subject` fits.
pub fn check_room(counts: RuleCounts, subject: &RuleSubject) -> Result<(), RuleError> {
    if counts.total >= MAX_RULES {
        return Err(RuleError::TooManyRules);
    }
    if matches!(subject, RuleSubject::Program { .. }) && counts.programs >= MAX_PROGRAM_RULES {
        return Err(RuleError::TooManyProgramRules);
    }
    if matches!(subject, RuleSubject::Device { .. }) && counts.devices >= MAX_DEVICE_RULES {
        return Err(RuleError::TooManyDeviceRules);
    }
    Ok(())
}

/// Checks a request and returns it cleaned up: names in lower case without a `.exe` or a
/// `*.` in front, no name twice, the timing checked against `now`.
pub fn normalize(
    request: &CreateRuleRequest,
    now: Timestamp,
) -> Result<CreateRuleRequest, RuleError> {
    timing::validate(&request.timing, now)?;
    let subject = match &request.subject {
        RuleSubject::Program { program } => {
            if request.action == RuleAction::Allow {
                return Err(RuleError::AllowForProgram);
            }
            let program = program_name(program).ok_or(RuleError::ProgramName)?;
            if let Some(reason) = protection(&program) {
                return Err(RuleError::Protected(reason));
            }
            RuleSubject::Program { program }
        }
        RuleSubject::Device { device_id } => {
            if request.action == RuleAction::Allow {
                return Err(RuleError::AllowForDevice);
            }
            RuleSubject::Device {
                device_id: *device_id,
            }
        }
        RuleSubject::Websites { names, device_id } => {
            let mut clean: Vec<String> = Vec::new();
            for raw in names {
                let name = clean_name(raw).ok_or_else(|| RuleError::InvalidName(raw.clone()))?;
                if is_public_suffix(&name) {
                    return Err(RuleError::PublicSuffix(name));
                }
                if request.action == RuleAction::Block && is_never_blocked(&name) {
                    return Err(RuleError::NeverBlocked(name));
                }
                if !clean.contains(&name) {
                    clean.push(name);
                }
            }
            // A name below another name of the rule is covered already.
            let covered: Vec<String> = clean
                .iter()
                .filter(|name| {
                    clean
                        .iter()
                        .any(|other| name.ends_with(&format!(".{other}")))
                })
                .cloned()
                .collect();
            clean.retain(|name| !covered.contains(name));
            if clean.is_empty() {
                return Err(RuleError::NoNames);
            }
            if clean.len() > MAX_NAMES_PER_RULE {
                return Err(RuleError::TooManyNames);
            }
            RuleSubject::Websites {
                names: clean,
                device_id: *device_id,
            }
        }
    };
    Ok(CreateRuleRequest {
        subject,
        action: request.action,
        mode: request.mode,
        timing: request.timing.clone(),
    })
}

/// A program name as it is kept: lower case, without `.exe`. `None` when it is empty, too long
/// or has a character a file name cannot have.
pub(crate) fn program_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name).trim_end();
    let valid = !name.is_empty()
        && name.chars().count() <= MAX_PROGRAM_NAME_CHARS
        && !name.starts_with('.')
        && name.chars().all(|c| {
            !c.is_control() && !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        });
    valid.then(|| name.to_owned())
}

/// A website name as it is kept: lower case, without a `*.`, a dot at the start or a dot at the
/// end. `None` when it is not a name that could belong to one website: a public suffix such as
/// `co.uk` is refused too.
pub(crate) fn website_name(raw: &str) -> Option<String> {
    clean_name(raw).filter(|name| !is_public_suffix(name))
}

/// The name to check, from what a person typed or pasted: a name, or an address of a page such
/// as `https://ads.example.com:8080/path?x=1`. `None` when no website name is in it.
pub fn name_to_check(raw: &str) -> Option<String> {
    let text = raw.trim();
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let text = text.split(['/', '?', '#']).next().unwrap_or_default();
    let text = text.rsplit_once('@').map_or(text, |(_, host)| host);
    let text = text.split_once(':').map_or(text, |(host, _)| host);
    clean_name(text)
}

/// [`website_name`] without the public suffix check.
fn clean_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_lowercase();
    let name = name.strip_prefix("*.").unwrap_or(&name);
    let name = name.trim_matches('.');
    if name.is_empty() || name.len() > 253 || !name.contains('.') {
        return None;
    }
    let labels_ok = name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    });
    // A number such as 1.2.3.4 is an address, not a website name.
    let last_is_number = name
        .rsplit('.')
        .next()
        .is_some_and(|label| label.chars().all(|c| c.is_ascii_digit()));
    (labels_ok && !last_is_number).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{RuleMode, RuleTiming};

    fn now() -> Timestamp {
        "2026-12-03T10:00:00Z".parse().unwrap()
    }

    fn program(name: &str) -> CreateRuleRequest {
        CreateRuleRequest {
            subject: RuleSubject::Program {
                program: name.to_owned(),
            },
            action: RuleAction::Block,
            mode: RuleMode::Enforce,
            timing: RuleTiming::Always,
        }
    }

    fn websites(names: &[&str], action: RuleAction) -> CreateRuleRequest {
        CreateRuleRequest {
            subject: RuleSubject::Websites {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                device_id: None,
            },
            action,
            mode: RuleMode::Enforce,
            timing: RuleTiming::Always,
        }
    }

    #[test]
    fn cleans_up_a_program_name() {
        let clean = normalize(&program("  Chrome.EXE "), now()).unwrap();
        assert_eq!(
            clean.subject,
            RuleSubject::Program {
                program: "chrome".to_owned()
            }
        );
    }

    #[test]
    fn refuses_a_program_that_must_not_be_blocked() {
        assert_eq!(
            normalize(&program("svchost.exe"), now()).unwrap_err(),
            RuleError::Protected(ProtectionReason::Windows)
        );
        assert!(matches!(
            normalize(&program("SpiderRed"), now()),
            Err(RuleError::Protected(ProtectionReason::SpiderRed))
        ));
    }

    #[test]
    fn refuses_a_program_name_that_is_not_a_file_name() {
        for name in [
            "",
            "   ",
            r"C:\tools\x",
            "a/b",
            "a?",
            ".hidden",
            &"x".repeat(65),
        ] {
            assert_eq!(
                normalize(&program(name), now()).unwrap_err(),
                RuleError::ProgramName,
                "{name}"
            );
        }
    }

    #[test]
    fn refuses_to_allow_a_program() {
        let mut request = program("chrome");
        request.action = RuleAction::Allow;
        assert_eq!(
            normalize(&request, now()).unwrap_err(),
            RuleError::AllowForProgram
        );
    }

    #[test]
    fn refuses_a_name_that_many_websites_share() {
        for name in ["co.uk", "*.com.au", "Co.Uk."] {
            assert!(
                matches!(
                    normalize(&websites(&[name], RuleAction::Block), now()),
                    Err(RuleError::PublicSuffix(_))
                ),
                "{name}"
            );
        }
        let one_site = normalize(&websites(&["example.co.uk"], RuleAction::Block), now()).unwrap();
        assert_eq!(
            one_site.subject,
            RuleSubject::Websites {
                names: vec!["example.co.uk".to_owned()],
                device_id: None,
            }
        );
    }

    #[test]
    fn finds_the_website_in_what_a_person_pasted() {
        for raw in [
            "Ads.Example.com",
            " https://ads.example.com/path/page?x=1#top ",
            "http://user:secret@ads.example.com:8080/",
            "ads.example.com.",
            "*.ads.example.com",
        ] {
            assert_eq!(
                name_to_check(raw).as_deref(),
                Some("ads.example.com"),
                "{raw}"
            );
        }
        for raw in [
            "",
            "   ",
            "https://",
            "localhost",
            "not a name",
            "http://:80/",
        ] {
            assert_eq!(name_to_check(raw), None, "{raw}");
        }
    }

    #[test]
    fn cleans_up_website_names_and_drops_repeats() {
        let clean = normalize(
            &websites(
                &[
                    "Ads.Example.com",
                    "*.tracker.net",
                    ".example.org.",
                    "ads.example.com",
                ],
                RuleAction::Block,
            ),
            now(),
        )
        .unwrap();
        assert_eq!(
            clean.subject,
            RuleSubject::Websites {
                names: vec![
                    "ads.example.com".to_owned(),
                    "tracker.net".to_owned(),
                    "example.org".to_owned()
                ],
                device_id: None
            }
        );
    }

    #[test]
    fn drops_a_name_that_another_name_of_the_rule_covers() {
        let clean = normalize(
            &websites(
                &[
                    "cdn.ads.example.com",
                    "ads.example.com",
                    "example.org",
                    "notexample.org",
                ],
                RuleAction::Block,
            ),
            now(),
        )
        .unwrap();
        assert_eq!(
            clean.subject,
            RuleSubject::Websites {
                names: vec![
                    "ads.example.com".to_owned(),
                    "example.org".to_owned(),
                    "notexample.org".to_owned()
                ],
                device_id: None
            }
        );
    }

    #[test]
    fn refuses_names_that_are_not_websites() {
        for name in [
            "localhost",
            "1.2.3.4",
            "a b.com",
            "-a.com",
            "a..com",
            "https://a.com",
            "a.com/x",
            "münchen.de",
            "",
        ] {
            assert!(
                matches!(
                    normalize(&websites(&[name], RuleAction::Block), now()),
                    Err(RuleError::InvalidName(_))
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn needs_one_name_and_at_most_eight() {
        assert_eq!(
            normalize(&websites(&[], RuleAction::Block), now()).unwrap_err(),
            RuleError::NoNames
        );
        let nine: Vec<String> = (0..9).map(|n| format!("site{n}.com")).collect();
        let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
        assert_eq!(
            normalize(&websites(&nine, RuleAction::Block), now()).unwrap_err(),
            RuleError::TooManyNames
        );
        assert!(normalize(&websites(&nine[..8], RuleAction::Block), now()).is_ok());
    }

    #[test]
    fn never_blocks_what_windows_needs_but_allows_it() {
        assert!(matches!(
            normalize(&websites(&["github.com"], RuleAction::Block), now()),
            Err(RuleError::NeverBlocked(_))
        ));
        assert!(normalize(&websites(&["github.com"], RuleAction::Allow), now()).is_ok());
    }

    #[test]
    fn checks_the_timing() {
        let mut request = program("chrome");
        request.timing = RuleTiming::Until { until: now() };
        assert_eq!(
            normalize(&request, now()).unwrap_err(),
            RuleError::Timing(TimingError::InPast)
        );
    }

    #[test]
    fn keeps_the_number_of_rules_small() {
        let subject = RuleSubject::Program {
            program: "chrome".to_owned(),
        };
        let counts = RuleCounts {
            total: 10,
            programs: MAX_PROGRAM_RULES,
            devices: 0,
        };
        assert_eq!(
            check_room(counts, &subject).unwrap_err(),
            RuleError::TooManyProgramRules
        );
        let sites = RuleSubject::Websites {
            names: vec!["a.com".to_owned()],
            device_id: None,
        };
        assert_eq!(check_room(counts, &sites), Ok(()));
        let full = RuleCounts {
            total: MAX_RULES,
            programs: 0,
            devices: 0,
        };
        assert_eq!(
            check_room(full, &sites).unwrap_err(),
            RuleError::TooManyRules
        );
    }

    #[test]
    fn keeps_a_device_rule_for_blocking_only() {
        let block = CreateRuleRequest {
            subject: RuleSubject::Device { device_id: 7 },
            action: RuleAction::Block,
            mode: RuleMode::Enforce,
            timing: RuleTiming::Always,
        };
        assert_eq!(normalize(&block, now()).unwrap().subject, block.subject);
        let allow = CreateRuleRequest {
            action: RuleAction::Allow,
            ..block
        };
        assert_eq!(
            normalize(&allow, now()).unwrap_err(),
            RuleError::AllowForDevice
        );
    }

    #[test]
    fn keeps_the_number_of_device_rules_small() {
        let device = RuleSubject::Device { device_id: 7 };
        let counts = RuleCounts {
            total: MAX_DEVICE_RULES,
            programs: 0,
            devices: MAX_DEVICE_RULES,
        };
        assert_eq!(
            check_room(counts, &device).unwrap_err(),
            RuleError::TooManyDeviceRules
        );
        let program = RuleSubject::Program {
            program: "chrome".to_owned(),
        };
        assert_eq!(check_room(counts, &program), Ok(()));
    }

    #[test]
    fn every_error_has_calm_words() {
        let errors = [
            RuleError::ProgramName,
            RuleError::Protected(ProtectionReason::Windows),
            RuleError::NoNames,
            RuleError::TooManyNames,
            RuleError::InvalidName("x".to_owned()),
            RuleError::NeverBlocked("x".to_owned()),
            RuleError::AllowForProgram,
            RuleError::AllowForDevice,
            RuleError::Timing(TimingError::NoDays),
            RuleError::TooManyRules,
            RuleError::TooManyProgramRules,
            RuleError::TooManyDeviceRules,
            RuleError::ProgramHasRule,
            RuleError::DeviceHasRule,
        ];
        for error in errors {
            let text = error.detail();
            assert!(!text.is_empty() && text.len() < 200, "{text}");
            for word in ["threat", "attack", "dangerous", "malware", "error"] {
                assert!(!text.to_lowercase().contains(word), "{text}");
            }
        }
    }
}
