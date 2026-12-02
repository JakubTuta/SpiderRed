//! Remembers which program files were looked at, and what they say about themselves (ADR-025).
//!
//! Safe code only: the calls to Windows are in `ffi::version_info`, and are passed in, so a test
//! can use its own.

use std::collections::HashSet;

use spiderred_core::directory;
use spiderred_core::net_source::ProgramFile;

use crate::ffi::version_info::{self, RawFileInfo};

/// How many file paths are remembered. When there are more, the list starts again, so a long
/// running service does not grow without end.
const MAX_PATHS: usize = 1024;

/// How many files wait to be picked up. A source nobody asks about does not grow without end.
const MAX_PENDING: usize = 256;

/// Reads the information of one file.
type Reader = fn(&str) -> Option<RawFileInfo>;

/// Reads each program file once, and holds the results until they are picked up.
pub(crate) struct FileCache {
    seen: HashSet<String>,
    pending: Vec<ProgramFile>,
    read: Reader,
}

impl FileCache {
    /// A cache that reads with Windows.
    pub(crate) fn new() -> Self {
        Self::with_reader(version_info::read)
    }

    fn with_reader(read: Reader) -> Self {
        Self {
            seen: HashSet::new(),
            pending: Vec::new(),
            read,
        }
    }

    /// Notes a program and the path of its file. The file is read the first time its path
    /// shows up, unless it is on another computer (reading it could block on the network) or
    /// the directory already knows the program.
    pub(crate) fn note(&mut self, program: &str, path: &str) {
        if path.starts_with(r"\\") || directory::program(program).is_some() {
            return;
        }
        let key = path.to_lowercase();
        if self.seen.contains(&key) || self.pending.len() >= MAX_PENDING {
            return;
        }
        if self.seen.len() >= MAX_PATHS {
            self.seen.clear();
        }
        self.seen.insert(key);
        if let Some(info) = (self.read)(path) {
            self.pending.push(ProgramFile {
                program: program.to_owned(),
                description: info.description,
                company: info.company,
            });
        }
    }

    /// The files read since the last call.
    pub(crate) fn take(&mut self) -> Vec<ProgramFile> {
        std::mem::take(&mut self.pending)
    }
}

impl Default for FileCache {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FileCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileCache")
            .field("seen", &self.seen.len())
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello() -> RawFileInfo {
        RawFileInfo {
            description: Some("Hello Tool".to_owned()),
            company: Some("Example Ltd".to_owned()),
        }
    }

    fn says_hello() -> FileCache {
        FileCache::with_reader(|_| Some(hello()))
    }

    fn says_nothing() -> FileCache {
        FileCache::with_reader(|_| None)
    }

    #[test]
    fn reports_each_file_once() {
        let mut cache = says_hello();
        cache.note("hellotool", r"C:\Tools\hellotool.exe");
        cache.note("hellotool", r"c:\tools\HELLOTOOL.EXE");

        let files = cache.take();
        assert_eq!(
            files,
            vec![ProgramFile {
                program: "hellotool".to_owned(),
                description: Some("Hello Tool".to_owned()),
                company: Some("Example Ltd".to_owned()),
            }]
        );
        assert!(cache.take().is_empty());

        // Seen files are not read again after they were picked up.
        cache.note("hellotool", r"C:\Tools\hellotool.exe");
        assert!(cache.take().is_empty());
    }

    #[test]
    fn reports_the_same_name_from_another_place_as_another_file() {
        let mut cache = says_hello();
        cache.note("setupx", r"C:\One\setupx.exe");
        cache.note("setupx", r"C:\Two\setupx.exe");
        assert_eq!(cache.take().len(), 2);
    }

    #[test]
    fn skips_network_paths() {
        let mut cache = says_hello();
        cache.note("hellotool", r"\\server\share\hellotool.exe");
        assert!(cache.take().is_empty());
    }

    #[test]
    fn skips_programs_the_directory_knows() {
        let mut cache = says_hello();
        cache.note("msedge", r"C:\Program Files\Edge\msedge.exe");
        assert!(cache.take().is_empty());
    }

    #[test]
    fn reports_nothing_for_a_file_without_information() {
        let mut cache = says_nothing();
        cache.note("hellotool", r"C:\Tools\hellotool.exe");
        assert!(cache.take().is_empty());
    }

    #[test]
    fn keeps_the_waiting_files_to_a_limit() {
        let mut cache = says_hello();
        for number in 0..(MAX_PENDING + 20) {
            cache.note("hellotool", &format!(r"C:\Tools\{number}\hellotool.exe"));
        }
        assert_eq!(cache.take().len(), MAX_PENDING);
    }
}
