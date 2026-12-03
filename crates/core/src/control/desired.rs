//! Which program files should be blocked right now (ADR-030).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::known_paths::KnownPaths;
use super::protection::protection;
use super::timing::is_active;
use crate::api::{Rule, RuleAction, RuleMode, RuleSubject};

/// What the rules about programs ask for at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesiredPrograms {
    /// The program files to block, each once, sorted by name without regard to case.
    pub paths: Vec<String>,
    /// The programs that are blocked, in lower case, sorted.
    pub blocked: Vec<String>,
    /// The programs that are only watched, in lower case, sorted. Nothing is blocked for them.
    pub watched: Vec<String>,
}

/// Works out what the rules about programs ask for at `now`. A rule that is off, whose timing
/// says no, or that names a protected program asks for nothing. Pausing is not handled here:
/// a pause means the caller asks for nothing at all.
pub fn desired_programs(
    rules: &[Rule],
    now: Timestamp,
    zone: &TimeZone,
    known: &KnownPaths,
) -> DesiredPrograms {
    let mut paths: BTreeMap<String, String> = BTreeMap::new();
    let mut blocked = Vec::new();
    let mut watched = Vec::new();
    for rule in rules {
        let RuleSubject::Program { program } = &rule.subject else {
            continue;
        };
        if rule.action != RuleAction::Block
            || !rule.enabled
            || !is_active(&rule.timing, now, zone)
            || protection(program).is_some()
        {
            continue;
        }
        let name = program.to_lowercase();
        match rule.mode {
            RuleMode::Enforce => {
                for path in known.paths_for(&name) {
                    paths
                        .entry(path.to_lowercase())
                        .or_insert_with(|| path.clone());
                }
                blocked.push(name);
            }
            RuleMode::WatchOnly => watched.push(name),
        }
    }
    blocked.sort();
    blocked.dedup();
    watched.sort();
    watched.dedup();
    DesiredPrograms {
        paths: paths.into_values().collect(),
        blocked,
        watched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::RuleTiming;

    fn now() -> Timestamp {
        "2026-12-03T10:00:00Z".parse().unwrap()
    }

    fn rule(id: i64, program: &str, mode: RuleMode, timing: RuleTiming) -> Rule {
        Rule {
            id,
            subject: RuleSubject::Program {
                program: program.to_owned(),
            },
            action: RuleAction::Block,
            mode,
            timing,
            enabled: true,
            in_effect: true,
            created_at: now(),
            blocked_lookups: 0,
            would_block_lookups: 0,
        }
    }

    fn known() -> KnownPaths {
        let mut known = KnownPaths::new();
        known.record("chrome", r"C:\Chrome\chrome.exe");
        known.record("chrome", r"D:\portable\chrome.exe");
        known.record("steam", r"C:\Steam\steam.exe");
        known
    }

    #[test]
    fn asks_for_every_copy_of_a_blocked_program() {
        let rules = [rule(1, "chrome", RuleMode::Enforce, RuleTiming::Always)];
        let desired = desired_programs(&rules, now(), &TimeZone::UTC, &known());
        assert_eq!(
            desired.paths,
            vec![
                r"C:\Chrome\chrome.exe".to_owned(),
                r"D:\portable\chrome.exe".to_owned()
            ]
        );
        assert_eq!(desired.blocked, vec!["chrome".to_owned()]);
        assert!(desired.watched.is_empty());
    }

    #[test]
    fn asks_for_nothing_for_a_program_that_is_only_watched() {
        let rules = [rule(1, "chrome", RuleMode::WatchOnly, RuleTiming::Always)];
        let desired = desired_programs(&rules, now(), &TimeZone::UTC, &known());
        assert!(desired.paths.is_empty());
        assert!(desired.blocked.is_empty());
        assert_eq!(desired.watched, vec!["chrome".to_owned()]);
    }

    #[test]
    fn leaves_out_rules_that_are_off_or_not_due() {
        let mut off = rule(1, "chrome", RuleMode::Enforce, RuleTiming::Always);
        off.enabled = false;
        let over = rule(
            2,
            "steam",
            RuleMode::Enforce,
            RuleTiming::Until { until: now() },
        );
        let desired = desired_programs(&[off, over], now(), &TimeZone::UTC, &known());
        assert_eq!(desired, DesiredPrograms::default());
    }

    #[test]
    fn never_asks_for_a_protected_program_even_if_a_rule_names_it() {
        let rules = [rule(1, "svchost", RuleMode::Enforce, RuleTiming::Always)];
        let mut known = known();
        known.record("svchost", r"C:\Windows\System32\svchost.exe");
        let desired = desired_programs(&rules, now(), &TimeZone::UTC, &known);
        assert_eq!(desired, DesiredPrograms::default());
    }

    #[test]
    fn lists_a_file_once_when_two_rules_cover_it() {
        let rules = [
            rule(1, "chrome", RuleMode::Enforce, RuleTiming::Always),
            rule(2, "Chrome", RuleMode::Enforce, RuleTiming::Always),
        ];
        let desired = desired_programs(&rules, now(), &TimeZone::UTC, &known());
        assert_eq!(desired.paths.len(), 2);
        assert_eq!(desired.blocked, vec!["chrome".to_owned()]);
    }

    #[test]
    fn blocks_a_program_with_no_known_file_yet_without_asking_windows_for_anything() {
        let rules = [rule(1, "newgame", RuleMode::Enforce, RuleTiming::Always)];
        let desired = desired_programs(&rules, now(), &TimeZone::UTC, &known());
        assert!(desired.paths.is_empty());
        assert_eq!(desired.blocked, vec!["newgame".to_owned()]);
    }

    #[test]
    fn ignores_rules_about_websites() {
        let mut sites = rule(1, "chrome", RuleMode::Enforce, RuleTiming::Always);
        sites.subject = RuleSubject::Websites {
            names: vec!["a.com".to_owned()],
            device_id: None,
        };
        let desired = desired_programs(&[sites], now(), &TimeZone::UTC, &known());
        assert_eq!(desired, DesiredPrograms::default());
    }
}
