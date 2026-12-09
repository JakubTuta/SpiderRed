//! The service log: one file that is moved aside when it gets too big.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A log file that never grows past `limit` bytes by much. When a write would pass it, the file
/// becomes `<name>.old` (replacing the one before) and a new one starts. A service runs for
/// weeks, so this has to happen while it runs, not only at start.
pub(crate) struct RotatingLog {
    path: PathBuf,
    old_path: PathBuf,
    file: File,
    written: u64,
    limit: u64,
}

impl RotatingLog {
    /// Opens `path` for adding to the end. A file that is already over the limit is moved aside.
    pub(crate) fn open(path: &Path, limit: u64) -> io::Result<Self> {
        let mut old_path = path.as_os_str().to_owned();
        old_path.push(".old");
        let file = open_for_append(path)?;
        let written = file.metadata()?.len();
        let mut log = Self {
            path: path.to_path_buf(),
            old_path: PathBuf::from(old_path),
            file,
            written,
            limit,
        };
        if written > limit {
            log.rotate();
        }
        Ok(log)
    }

    /// Moves the file aside and starts a new one. When that is not possible, the file is emptied
    /// instead: a log that cannot rotate must still not fill the disk.
    fn rotate(&mut self) {
        let moved =
            std::fs::rename(&self.path, &self.old_path).and_then(|()| open_for_append(&self.path));
        match moved {
            Ok(file) => self.file = file,
            Err(_) => {
                // Nothing can be logged about this: the log is what failed.
                let _ = self.file.set_len(0);
            }
        }
        self.written = 0;
    }
}

impl Write for RotatingLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.limit {
            self.rotate();
        }
        let count = self.file.write(buf)?;
        self.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn open_for_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A folder for one test, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "spiderred-log-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn log(&self) -> PathBuf {
            self.0.join("service.log")
        }

        fn old(&self) -> PathBuf {
            self.0.join("service.log.old")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn text(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn moves_the_log_aside_while_running_when_it_passes_the_limit() {
        let folder = Folder::new();
        let mut log = RotatingLog::open(&folder.log(), 100).unwrap();

        log.write_all(&[b'a'; 60]).unwrap();
        log.write_all(&[b'b'; 60]).unwrap();
        log.flush().unwrap();

        assert_eq!(text(&folder.old()), "a".repeat(60));
        assert_eq!(text(&folder.log()), "b".repeat(60));
    }

    #[test]
    fn keeps_one_old_log_and_drops_the_one_before() {
        let folder = Folder::new();
        let mut log = RotatingLog::open(&folder.log(), 100).unwrap();

        for byte in *b"abc" {
            log.write_all(&[byte; 60]).unwrap();
        }
        log.flush().unwrap();

        assert_eq!(text(&folder.old()), "b".repeat(60));
        assert_eq!(text(&folder.log()), "c".repeat(60));
    }

    #[test]
    fn moves_a_log_that_is_too_big_at_start() {
        let folder = Folder::new();
        std::fs::write(folder.log(), "x".repeat(150)).unwrap();

        let mut log = RotatingLog::open(&folder.log(), 100).unwrap();
        log.write_all(b"new").unwrap();
        log.flush().unwrap();

        assert_eq!(text(&folder.old()), "x".repeat(150));
        assert_eq!(text(&folder.log()), "new");
    }

    #[test]
    fn adds_to_a_log_that_is_small_enough() {
        let folder = Folder::new();
        std::fs::write(folder.log(), "before ").unwrap();

        let mut log = RotatingLog::open(&folder.log(), 100).unwrap();
        log.write_all(b"after").unwrap();
        log.flush().unwrap();

        assert_eq!(text(&folder.log()), "before after");
        assert!(!folder.old().exists());
    }

    #[test]
    fn writes_one_line_bigger_than_the_limit_into_an_empty_log() {
        let folder = Folder::new();
        let mut log = RotatingLog::open(&folder.log(), 10).unwrap();

        log.write_all(&[b'z'; 50]).unwrap();
        log.flush().unwrap();

        assert_eq!(text(&folder.log()), "z".repeat(50));
        assert!(!folder.old().exists(), "nothing to move aside");
    }
}
