//! What is never blocked (ADR-030): the programs that keep Windows and SpiderRed working, and
//! the website names that Windows and SpiderRed need to tell that the internet works.
//!
//! A person who blocks the wrong thing here would lose their internet, their updates or their
//! antivirus without understanding why. These lists are short and fixed on purpose.

use crate::api::ServiceCategory;
use crate::directory;
use crate::net_source::{PROTECTED_PROGRAM, SYSTEM_PROGRAM, UNKNOWN_PROGRAM};

/// `name<TAB>nothing`: one website name per line, with `#` comment lines.
const NEVER_BLOCK_DATA: &str = include_str!("../../data/never_block.tsv");

/// Programs that are part of Windows or of its security, by file name without `.exe`. The
/// directory knows many more by their category; these are the ones that matter most, and they
/// stay protected even if the directory changes.
const FIXED_WINDOWS: &[&str] = &[
    "svchost",
    "lsass",
    "services",
    "csrss",
    "wininit",
    "winlogon",
    "dwm",
    "smss",
    "system",
    "explorer",
    "spoolsv",
    "taskhostw",
    "sihost",
    "searchhost",
    "runtimebroker",
    "trustedinstaller",
    "tiworker",
];

/// Programs that protect the PC.
const FIXED_SECURITY: &[&str] = &[
    "msmpeng",
    "nissrv",
    "mpdefendercoreservice",
    "securityhealthservice",
];

/// Programs that install updates.
const FIXED_UPDATES: &[&str] = &["wuauclt", "usocoreworker", "musnotification"];

/// The programs of SpiderRed and the window it shows itself in.
const FIXED_OWN: &[&str] = &[
    "spiderred",
    "spiderred-service",
    "spiderred-desktop",
    "msedgewebview2",
];

/// Why a program cannot be blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectionReason {
    /// A part of Windows.
    Windows,
    /// Protects the PC.
    Security,
    /// Downloads updates.
    Updates,
    /// SpiderRed itself, or the window it uses.
    SpiderRed,
    /// There is no real program name behind it.
    NotNamed,
}

impl ProtectionReason {
    /// A plain explanation for the person who tried to block it.
    pub const fn explanation(self) -> &'static str {
        match self {
            Self::Windows => {
                "This is a part of Windows. Blocking it could stop the PC from working properly, so SpiderRed does not allow it."
            }
            Self::Security => {
                "This program protects your PC. Blocking it would leave the PC without protection, so SpiderRed does not allow it."
            }
            Self::Updates => {
                "This program installs updates. Blocking it would stop the PC from getting fixes, so SpiderRed does not allow it."
            }
            Self::SpiderRed => {
                "This is SpiderRed, or the window it is shown in. Blocking it would stop SpiderRed from working, so it is not allowed."
            }
            Self::NotNamed => {
                "SpiderRed does not know which program this is, so it cannot block it. Block a program that has a name."
            }
        }
    }
}

/// Why a program may not be blocked, or `None` when it may. `program` is the name as the UI
/// shows it: a file name without `.exe`, or one of the three special names.
pub fn protection(program: &str) -> Option<ProtectionReason> {
    // A rule keeps the name in lower case, so the three labels are compared that way too.
    let name = program.to_ascii_lowercase();
    if [SYSTEM_PROGRAM, PROTECTED_PROGRAM, UNKNOWN_PROGRAM]
        .iter()
        .any(|label| label.eq_ignore_ascii_case(&name))
    {
        return Some(ProtectionReason::NotNamed);
    }
    let listed = |list: &[&str]| list.contains(&name.as_str());
    if listed(FIXED_OWN) {
        return Some(ProtectionReason::SpiderRed);
    }
    if listed(FIXED_WINDOWS) {
        return Some(ProtectionReason::Windows);
    }
    if listed(FIXED_SECURITY) {
        return Some(ProtectionReason::Security);
    }
    if listed(FIXED_UPDATES) {
        return Some(ProtectionReason::Updates);
    }
    match directory::program(&name)?.category {
        ServiceCategory::Windows => Some(ProtectionReason::Windows),
        ServiceCategory::Security => Some(ProtectionReason::Security),
        ServiceCategory::Updates => Some(ProtectionReason::Updates),
        _ => None,
    }
}

/// Whether the program file at `path` must never be blocked, whatever it is called: it is in
/// the Windows folder, or in the folder SpiderRed is installed in. The comparison ignores case
/// and the kind of slash.
pub fn path_is_protected(path: &str, system_root: &str, own_folder: &str) -> bool {
    [system_root, own_folder]
        .into_iter()
        .any(|folder| path_is_inside(path, folder))
}

fn path_is_inside(path: &str, folder: &str) -> bool {
    let folder = normalize_path(folder);
    if folder.is_empty() {
        return false;
    }
    let path = normalize_path(path);
    path.strip_prefix(&folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Whether a website name may never be blocked: Windows and SpiderRed need it, or it is not a
/// website at all (a name on the home network, a reverse lookup, the self-test).
pub fn is_never_blocked(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let reverse_lookup = name.rsplit('.').next() == Some("arpa");
    if !name.contains('.') || reverse_lookup || name == crate::dns_sensor::SELF_TEST_NAME {
        return true;
    }
    NEVER_BLOCK_DATA
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .any(|known| name == known || name.ends_with(&format!(".{known}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_the_programs_that_keep_windows_running() {
        for name in ["svchost", "lsass", "Services", "csrss", "winlogon", "dwm"] {
            assert_eq!(protection(name), Some(ProtectionReason::Windows), "{name}");
        }
    }

    #[test]
    fn protects_security_and_update_programs() {
        assert_eq!(protection("MsMpEng"), Some(ProtectionReason::Security));
        assert_eq!(protection("wuauclt"), Some(ProtectionReason::Updates));
    }

    #[test]
    fn protects_spiderred_and_its_window() {
        for name in ["spiderred", "spiderred-service", "msedgewebview2"] {
            assert_eq!(
                protection(name),
                Some(ProtectionReason::SpiderRed),
                "{name}"
            );
        }
    }

    #[test]
    fn protects_the_three_names_that_are_not_programs() {
        for name in [SYSTEM_PROGRAM, PROTECTED_PROGRAM, UNKNOWN_PROGRAM] {
            assert_eq!(protection(name), Some(ProtectionReason::NotNamed), "{name}");
            // A rule keeps names in lower case: the labels must be found that way too.
            let lower = name.to_lowercase();
            assert_eq!(
                protection(&lower),
                Some(ProtectionReason::NotNamed),
                "{lower}"
            );
        }
    }

    #[test]
    fn lets_ordinary_programs_be_blocked() {
        for name in [
            "chrome", "firefox", "spotify", "discord", "my-game", "steam",
        ] {
            assert_eq!(protection(name), None, "{name}");
        }
    }

    #[test]
    fn protects_what_the_directory_files_under_windows_security_or_updates() {
        // Everything in the directory under those three categories is protected, and nothing
        // else is, apart from the fixed lists above.
        let mut checked = 0;
        for line in include_str!("../../data/programs.tsv")
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        {
            let name = line.split('\t').next().unwrap();
            let category = directory::program(name).unwrap().category;
            let expected = matches!(
                category,
                ServiceCategory::Windows | ServiceCategory::Security | ServiceCategory::Updates
            );
            if expected {
                assert!(protection(name).is_some(), "{name}");
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn explains_every_reason_in_plain_words() {
        for reason in [
            ProtectionReason::Windows,
            ProtectionReason::Security,
            ProtectionReason::Updates,
            ProtectionReason::SpiderRed,
            ProtectionReason::NotNamed,
        ] {
            let text = reason.explanation();
            assert!(text.len() < 200, "{text}");
            for word in ["threat", "attack", "dangerous", "malware"] {
                assert!(!text.to_lowercase().contains(word), "{text}");
            }
        }
    }

    #[test]
    fn protects_files_in_the_windows_folder_and_in_spiderreds_own_folder() {
        let windows = r"C:\Windows";
        let own = r"C:\Program Files\SpiderRed";
        assert!(path_is_protected(
            r"C:\Windows\System32\svchost.exe",
            windows,
            own
        ));
        assert!(path_is_protected(r"c:\windows\explorer.exe", windows, own));
        assert!(path_is_protected(
            r"C:\Program Files\SpiderRed\spiderred.exe",
            windows,
            own
        ));
        assert!(path_is_protected(
            "C:/Program Files/SpiderRed/spiderred.exe",
            windows,
            own
        ));
        assert!(!path_is_protected(
            r"C:\Program Files\Google\Chrome\chrome.exe",
            windows,
            own
        ));
        // A folder that only starts with the same letters is another folder.
        assert!(!path_is_protected(r"C:\WindowsApps\tool.exe", windows, own));
        assert!(!path_is_protected(r"C:\Windows.old\tool.exe", windows, own));
    }

    #[test]
    fn protects_nothing_by_path_when_the_folders_are_not_known() {
        assert!(!path_is_protected(r"C:\Windows\explorer.exe", "", ""));
    }

    #[test]
    fn never_blocks_what_windows_and_spiderred_need() {
        for name in [
            "github.com",
            "raw.githubusercontent.com",
            "www.msftconnecttest.com",
            "time.windows.com",
            "download.windowsupdate.com",
            "GitHub.com.",
        ] {
            assert!(is_never_blocked(name), "{name}");
        }
    }

    #[test]
    fn never_blocks_what_is_not_a_website() {
        for name in [
            "printer",
            "1.1.168.192.in-addr.arpa",
            "spiderred-check.invalid",
        ] {
            assert!(is_never_blocked(name), "{name}");
        }
    }

    #[test]
    fn lets_ordinary_websites_be_blocked_and_matches_whole_labels_only() {
        for name in [
            "doubleclick.net",
            "example.com",
            "notgithub.com",
            "xgithub.com",
        ] {
            assert!(!is_never_blocked(name), "{name}");
        }
    }
}
