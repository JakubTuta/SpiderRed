//! Keeps the program blocks of Windows in step with the files that should be blocked (ADR-031).
//!
//! Safe code only. The calls to Windows are behind [`Engine`], so the planning can be tested with
//! a fake one. A set of blocks is held by one Windows session that ends with the service, so a
//! stopped or crashed service never leaves anything blocked. A change is made in one
//! transaction: either all of it happens or none of it, and the old blocks stay.

use std::collections::{HashMap, HashSet};

use spiderred_core::control::protection::path_is_protected;
use spiderred_core::net_source::{
    NetSourceError, ProgramBlockOutcome, ProgramBlockReport, ProgramBlockStatus,
};

/// The path as Windows knows the file: long names, links followed, no `\\?\` prefix. Windows
/// matches a program by that path, so a block on `C:\PROGRA~1\App\app.exe` would match nothing
/// and say nothing. The path as given when the file cannot be opened (it may be gone).
pub(crate) fn real_path(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(real) => without_verbatim_prefix(&real.to_string_lossy()),
        Err(_) => path.to_owned(),
    }
}

/// `\\?\C:\a` is `C:\a`, and `\\?\UNC\server\share` is `\\server\share`.
fn without_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

/// What came of asking Windows to block one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Added {
    /// The file is blocked by these filters.
    Filters(Vec<u64>),
    /// The file is not there (any more).
    Missing,
    /// Windows could not make sense of the file, for another reason.
    Unusable,
}

/// The calls to Windows that blocking a file needs.
pub(crate) trait Engine: Sized {
    /// Starts a session whose blocks end when it ends.
    fn open() -> Result<Self, NetSourceError>;
    /// Starts a transaction.
    fn begin(&mut self) -> Result<(), NetSourceError>;
    /// Adds the filters that stop `path`, inside the transaction.
    fn block(&mut self, path: &str) -> Result<Added, NetSourceError>;
    /// Removes filters, inside the transaction. Filters that are gone already are not an error.
    fn unblock(&mut self, filters: &[u64]) -> Result<(), NetSourceError>;
    /// Makes the transaction final.
    fn commit(&mut self) -> Result<(), NetSourceError>;
    /// Undoes the transaction. Does nothing when there is none.
    fn abort(&mut self);
}

/// The folders whose files are never blocked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Folders {
    /// The Windows folder.
    pub system_root: String,
    /// The folder SpiderRed is installed in.
    pub own: String,
}

/// A session and what it blocks. Dropping it ends the session, and with it every block.
struct Held<E> {
    engine: E,
    /// The filters of each file, by the file's path in lower case.
    filters: HashMap<String, Vec<u64>>,
}

/// The files that are blocked right now.
pub(crate) struct Blocks<E: Engine> {
    held: Option<Held<E>>,
}

impl<E: Engine> Default for Blocks<E> {
    fn default() -> Self {
        Self { held: None }
    }
}

impl<E: Engine> std::fmt::Debug for Blocks<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocks")
            .field(
                "files",
                &self.held.as_ref().map_or(0, |held| held.filters.len()),
            )
            .finish()
    }
}

fn outcome(path: &str, status: ProgramBlockStatus) -> ProgramBlockOutcome {
    ProgramBlockOutcome {
        path: path.to_owned(),
        status,
    }
}

impl<E: Engine> Blocks<E> {
    /// Makes exactly the files in `wanted` blocked, and no others. Protected files are left
    /// out. On an error nothing changes: the files that were blocked stay blocked.
    pub(crate) fn apply(
        &mut self,
        wanted: &[String],
        folders: &Folders,
    ) -> Result<ProgramBlockReport, NetSourceError> {
        let mut outcomes = Vec::with_capacity(wanted.len());
        let mut files: Vec<(String, &str)> = Vec::new();
        let mut seen = HashSet::new();
        for path in wanted {
            let key = path.to_lowercase();
            if !seen.insert(key.clone()) {
                continue;
            }
            // The protected folders are named as Windows names them, and a file can be reached
            // by a short or a linked name too.
            let protected =
                |name: &str| path_is_protected(name, &folders.system_root, &folders.own);
            if protected(path) || protected(&real_path(path)) {
                outcomes.push(outcome(path, ProgramBlockStatus::Protected));
            } else {
                files.push((key, path));
            }
        }
        if files.is_empty() {
            // Nothing to block: end the session, so Windows holds nothing for us.
            self.held = None;
            return Ok(ProgramBlockReport { outcomes });
        }

        if self.held.is_none() {
            self.held = Some(Held {
                engine: E::open()?,
                filters: HashMap::new(),
            });
        }
        let Some(held) = self.held.as_mut() else {
            return Ok(ProgramBlockReport { outcomes });
        };

        let wanted_keys: HashSet<&str> = files.iter().map(|(key, _)| key.as_str()).collect();
        let remove: Vec<String> = held
            .filters
            .keys()
            .filter(|key| !wanted_keys.contains(key.as_str()))
            .cloned()
            .collect();
        let add: Vec<&(String, &str)> = files
            .iter()
            .filter(|(key, _)| !held.filters.contains_key(key))
            .collect();

        let mut missing = HashSet::new();
        let mut unusable = HashSet::new();
        if !remove.is_empty() || !add.is_empty() {
            let changes = Changes {
                remove: &remove,
                add: &add,
            };
            let done = match changes.run(held) {
                Ok(done) => done,
                Err(error) => {
                    held.engine.abort();
                    return Err(error);
                }
            };
            for key in &remove {
                held.filters.remove(key);
            }
            for (key, status) in done {
                match status {
                    Added::Filters(ids) => {
                        held.filters.insert(key, ids);
                    }
                    Added::Missing => {
                        missing.insert(key);
                    }
                    Added::Unusable => {
                        unusable.insert(key);
                    }
                }
            }
        }

        for (key, path) in &files {
            let status = if held.filters.contains_key(key) {
                ProgramBlockStatus::Applied
            } else if missing.contains(key) {
                ProgramBlockStatus::Missing
            } else if unusable.contains(key) {
                ProgramBlockStatus::Failed
            } else {
                // Asked for before, and not blocked: it was found missing or unusable then.
                ProgramBlockStatus::Missing
            };
            outcomes.push(outcome(path, status));
        }
        if held.filters.is_empty() {
            self.held = None;
        }
        Ok(ProgramBlockReport { outcomes })
    }
}

/// One transaction's worth of work.
struct Changes<'a> {
    remove: &'a [String],
    add: &'a [&'a (String, &'a str)],
}

impl Changes<'_> {
    /// Does the work inside one transaction and commits it. Returns what became of each file
    /// that was added.
    fn run<E: Engine>(&self, held: &mut Held<E>) -> Result<Vec<(String, Added)>, NetSourceError> {
        held.engine.begin()?;
        for key in self.remove {
            if let Some(filters) = held.filters.get(key) {
                held.engine.unblock(filters)?;
            }
        }
        let mut done = Vec::with_capacity(self.add.len());
        for (key, path) in self.add.iter().copied() {
            done.push((key.clone(), held.engine.block(&real_path(path))?));
        }
        held.engine.commit()?;
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    thread_local! {
        /// What the fake engine of this test was asked, in order.
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static NEXT_ID: RefCell<u64> = const { RefCell::new(1) };
        static OPEN_FAILS: RefCell<bool> = const { RefCell::new(false) };
    }

    fn note(text: impl Into<String>) {
        LOG.with(|log| log.borrow_mut().push(text.into()));
    }

    fn log() -> Vec<String> {
        LOG.with(|log| log.borrow().clone())
    }

    fn clear_log() {
        LOG.with(|log| log.borrow_mut().clear());
    }

    /// Windows, as far as these tests need it. A path with `missing` in it is not there, one
    /// with `locked` cannot be read, one with `boom` makes the transaction fail.
    struct Fake;

    impl Engine for Fake {
        fn open() -> Result<Self, NetSourceError> {
            if OPEN_FAILS.with(|fails| *fails.borrow()) {
                return Err(NetSourceError::Os {
                    operation: "FwpmEngineOpen0",
                    code: 5,
                });
            }
            note("open");
            Ok(Self)
        }

        fn begin(&mut self) -> Result<(), NetSourceError> {
            note("begin");
            Ok(())
        }

        fn block(&mut self, path: &str) -> Result<Added, NetSourceError> {
            if path.contains("boom") {
                return Err(NetSourceError::Os {
                    operation: "FwpmFilterAdd0",
                    code: 0x8032_0005,
                });
            }
            if path.contains("missing") {
                note(format!("missing {path}"));
                return Ok(Added::Missing);
            }
            if path.contains("locked") {
                note(format!("unusable {path}"));
                return Ok(Added::Unusable);
            }
            note(format!("block {path}"));
            let first = NEXT_ID.with(|next| {
                let mut next = next.borrow_mut();
                let first = *next;
                *next += 4;
                first
            });
            Ok(Added::Filters((first..first + 4).collect()))
        }

        fn unblock(&mut self, filters: &[u64]) -> Result<(), NetSourceError> {
            note(format!("unblock {}", filters[0]));
            Ok(())
        }

        fn commit(&mut self) -> Result<(), NetSourceError> {
            note("commit");
            Ok(())
        }

        fn abort(&mut self) {
            note("abort");
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            note("close");
        }
    }

    fn folders() -> Folders {
        Folders {
            system_root: r"C:\Windows".to_owned(),
            own: r"C:\Program Files\SpiderRed".to_owned(),
        }
    }

    fn paths(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|&path| (*path).to_owned()).collect()
    }

    fn statuses(report: &ProgramBlockReport) -> Vec<(&str, ProgramBlockStatus)> {
        report
            .outcomes
            .iter()
            .map(|outcome| (outcome.path.as_str(), outcome.status))
            .collect()
    }

    fn fresh() -> Blocks<Fake> {
        clear_log();
        OPEN_FAILS.with(|fails| *fails.borrow_mut() = false);
        Blocks::default()
    }

    #[test]
    fn blocks_each_file_in_one_transaction() {
        let mut blocks = fresh();
        let report = blocks
            .apply(&paths(&[r"C:\A\a.exe", r"D:\B\b.exe"]), &folders())
            .unwrap();
        assert_eq!(
            statuses(&report),
            [
                (r"C:\A\a.exe", ProgramBlockStatus::Applied),
                (r"D:\B\b.exe", ProgramBlockStatus::Applied)
            ]
        );
        assert_eq!(
            log(),
            [
                "open",
                "begin",
                r"block C:\A\a.exe",
                r"block D:\B\b.exe",
                "commit"
            ]
        );
    }

    #[test]
    fn does_nothing_when_what_is_blocked_has_not_changed() {
        let mut blocks = fresh();
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        clear_log();
        let report = blocks.apply(&paths(&[r"c:\a\A.EXE"]), &folders()).unwrap();
        assert!(log().is_empty(), "{:?}", log());
        assert_eq!(report.outcomes[0].status, ProgramBlockStatus::Applied);
    }

    #[test]
    fn adds_new_files_and_removes_old_ones_in_the_same_transaction() {
        let mut blocks = fresh();
        blocks
            .apply(&paths(&[r"C:\A\a.exe", r"C:\B\b.exe"]), &folders())
            .unwrap();
        clear_log();
        let report = blocks
            .apply(&paths(&[r"C:\B\b.exe", r"C:\C\c.exe"]), &folders())
            .unwrap();
        let log = log();
        assert_eq!(log.len(), 4, "{log:?}");
        assert_eq!(log[0], "begin");
        assert!(log[1].starts_with("unblock "));
        assert_eq!(log[2], r"block C:\C\c.exe");
        assert_eq!(log[3], "commit");
        assert!(
            statuses(&report)
                .iter()
                .all(|(_, status)| *status == ProgramBlockStatus::Applied)
        );
    }

    #[test]
    fn ends_the_session_when_nothing_is_to_be_blocked() {
        let mut blocks = fresh();
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        clear_log();
        let report = blocks.apply(&[], &folders()).unwrap();
        assert_eq!(log(), ["close"]);
        assert!(report.outcomes.is_empty());
        // Asking again opens a new session.
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        assert_eq!(log()[1], "open");
    }

    #[test]
    fn takes_the_prefix_off_a_path_that_windows_spells_the_long_way() {
        assert_eq!(without_verbatim_prefix(r"\\?\C:\A\a.exe"), r"C:\A\a.exe");
        assert_eq!(
            without_verbatim_prefix(r"\\?\UNC\server\share\a.exe"),
            r"\\server\share\a.exe"
        );
        assert_eq!(without_verbatim_prefix(r"C:\A\a.exe"), r"C:\A\a.exe");
    }

    #[test]
    fn spells_an_existing_file_the_way_windows_does_and_leaves_a_missing_one_alone() {
        let folder =
            std::env::temp_dir().join(format!("spiderred-real-path-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("Real.EXE");
        std::fs::write(&file, b"x").unwrap();
        // A way round the folder: `..` and a folder that is gone from the middle.
        let roundabout = folder
            .join("..")
            .join(folder.file_name().unwrap())
            .join("Real.EXE");
        let real = real_path(&roundabout.to_string_lossy());
        std::fs::remove_dir_all(&folder).unwrap();

        assert!(!real.starts_with(r"\\?\"), "{real}");
        assert!(!real.contains(".."), "{real}");
        assert!(real.ends_with(r"Real.EXE"), "{real}");
        assert_eq!(real_path(r"C:\missing\m.exe"), r"C:\missing\m.exe");
    }

    #[test]
    fn never_sends_a_protected_file_to_windows() {
        let mut blocks = fresh();
        let report = blocks
            .apply(
                &paths(&[
                    r"C:\Windows\System32\svchost.exe",
                    r"C:\Program Files\SpiderRed\spiderred.exe",
                    r"C:\A\a.exe",
                ]),
                &folders(),
            )
            .unwrap();
        assert!(!log().iter().any(|line| line.contains("Windows")));
        assert!(!log().iter().any(|line| line.contains("SpiderRed")));
        let found = statuses(&report);
        assert!(found.contains(&(
            r"C:\Windows\System32\svchost.exe",
            ProgramBlockStatus::Protected
        )));
        assert!(found.contains(&(
            r"C:\Program Files\SpiderRed\spiderred.exe",
            ProgramBlockStatus::Protected
        )));
        assert!(found.contains(&(r"C:\A\a.exe", ProgramBlockStatus::Applied)));
    }

    #[test]
    fn opens_no_session_when_everything_is_protected() {
        let mut blocks = fresh();
        let report = blocks
            .apply(&paths(&[r"C:\Windows\explorer.exe"]), &folders())
            .unwrap();
        assert!(log().is_empty());
        assert_eq!(report.outcomes[0].status, ProgramBlockStatus::Protected);
    }

    #[test]
    fn says_which_files_are_gone_and_which_cannot_be_read() {
        let mut blocks = fresh();
        let report = blocks
            .apply(
                &paths(&[r"C:\missing\m.exe", r"C:\locked\l.exe", r"C:\A\a.exe"]),
                &folders(),
            )
            .unwrap();
        assert_eq!(
            statuses(&report),
            [
                (r"C:\missing\m.exe", ProgramBlockStatus::Missing),
                (r"C:\locked\l.exe", ProgramBlockStatus::Failed),
                (r"C:\A\a.exe", ProgramBlockStatus::Applied)
            ]
        );
        assert_eq!(report.failed(), 1);
    }

    #[test]
    fn holds_no_session_when_no_file_could_be_blocked() {
        let mut blocks = fresh();
        blocks
            .apply(&paths(&[r"C:\missing\m.exe"]), &folders())
            .unwrap();
        assert_eq!(log().last().map(String::as_str), Some("close"));
    }

    #[test]
    fn lists_a_file_once_whatever_the_case() {
        let mut blocks = fresh();
        let report = blocks
            .apply(&paths(&[r"C:\A\a.exe", r"c:\a\A.EXE"]), &folders())
            .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(log().iter().filter(|l| l.starts_with("block")).count(), 1);
    }

    #[test]
    fn keeps_the_old_blocks_when_a_change_fails() {
        let mut blocks = fresh();
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        clear_log();
        let error = blocks
            .apply(&paths(&[r"C:\A\a.exe", r"C:\boom\b.exe"]), &folders())
            .unwrap_err();
        assert!(matches!(error, NetSourceError::Os { .. }));
        assert_eq!(log(), ["begin", "abort"]);

        // The old file is still held: asking for it alone changes nothing.
        clear_log();
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        assert!(log().is_empty(), "{:?}", log());
    }

    #[test]
    fn reports_an_error_when_the_session_cannot_be_opened_and_tries_again_later() {
        let mut blocks = fresh();
        OPEN_FAILS.with(|fails| *fails.borrow_mut() = true);
        assert!(blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).is_err());
        OPEN_FAILS.with(|fails| *fails.borrow_mut() = false);
        let report = blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        assert_eq!(report.outcomes[0].status, ProgramBlockStatus::Applied);
    }

    #[test]
    fn ends_the_session_when_the_blocks_are_dropped() {
        let mut blocks = fresh();
        blocks.apply(&paths(&[r"C:\A\a.exe"]), &folders()).unwrap();
        clear_log();
        drop(blocks);
        assert_eq!(log(), ["close"]);
    }
}
