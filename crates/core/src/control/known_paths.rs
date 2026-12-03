//! Which program files were seen under which program name (ADR-030).
//!
//! A rule names a program, not a file. Windows blocks files, so the rule covers every file that
//! was seen with that name. This is a small, bounded memory of those files.

use std::collections::HashMap;

use super::limits::{MAX_KNOWN_PROGRAMS, MAX_PATHS_PER_PROGRAM};

/// The files of every program name that was seen. Names are compared without regard to case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownPaths {
    by_name: HashMap<String, Vec<String>>,
}

impl KnownPaths {
    /// Nothing known yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers that `path` was seen for `name`. Returns `true` when that was news.
    ///
    /// Beyond [`MAX_PATHS_PER_PROGRAM`] files for one name, or [`MAX_KNOWN_PROGRAMS`] names,
    /// the new one is not remembered, so a program that starts from a new folder every time
    /// cannot grow the list without end.
    pub fn record(&mut self, name: &str, path: &str) -> bool {
        let key = name.to_lowercase();
        if !self.by_name.contains_key(&key) && self.by_name.len() >= MAX_KNOWN_PROGRAMS {
            return false;
        }
        let paths = self.by_name.entry(key).or_default();
        if paths.iter().any(|known| known.eq_ignore_ascii_case(path)) {
            return false;
        }
        if paths.len() >= MAX_PATHS_PER_PROGRAM {
            return false;
        }
        paths.push(path.to_owned());
        true
    }

    /// The files seen for `name`, oldest first.
    pub fn paths_for(&self, name: &str) -> &[String] {
        self.by_name
            .get(&name.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// How many program names are known.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether nothing is known.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_every_copy_of_a_program() {
        let mut known = KnownPaths::new();
        assert!(known.record("chrome", r"C:\Program Files\Google\Chrome\chrome.exe"));
        assert!(known.record("Chrome", r"D:\portable\chrome.exe"));
        assert_eq!(known.paths_for("CHROME").len(), 2);
        assert_eq!(known.len(), 1);
    }

    #[test]
    fn says_a_path_is_old_news_when_the_case_differs() {
        let mut known = KnownPaths::new();
        assert!(known.record("a", r"C:\A\a.exe"));
        assert!(!known.record("a", r"c:\a\A.EXE"));
        assert_eq!(known.paths_for("a").len(), 1);
    }

    #[test]
    fn knows_nothing_about_a_program_it_has_not_seen() {
        assert!(KnownPaths::new().paths_for("x").is_empty());
        assert!(KnownPaths::new().is_empty());
    }

    #[test]
    fn stops_remembering_files_of_one_name_after_sixteen() {
        let mut known = KnownPaths::new();
        for n in 0..MAX_PATHS_PER_PROGRAM {
            assert!(known.record("a", &format!(r"C:\{n}\a.exe")));
        }
        assert!(!known.record("a", r"C:\one-more\a.exe"));
        assert_eq!(known.paths_for("a").len(), MAX_PATHS_PER_PROGRAM);
    }

    #[test]
    fn stops_remembering_names_after_the_limit() {
        let mut known = KnownPaths::new();
        for n in 0..MAX_KNOWN_PROGRAMS {
            assert!(known.record(&format!("p{n}"), r"C:\x.exe"));
        }
        assert!(!known.record("one-more", r"C:\x.exe"));
        // A name that is known can still get a file.
        assert!(known.record("p0", r"C:\y.exe"));
        assert_eq!(known.len(), MAX_KNOWN_PROGRAMS);
    }
}
