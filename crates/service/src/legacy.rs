//! Moves the data that earlier versions kept in `%ProgramData%\SpiderRed` into the data folder
//! of the install folder, once (ADR-037).

use std::io;
use std::path::Path;

/// The database and its write-ahead files. `spiderred.db` goes last, because its presence is
/// what says that the move is complete.
const DATABASE_FILES: [&str; 3] = ["spiderred.db-wal", "spiderred.db-shm", "spiderred.db"];
/// The folder of block list copies, next to the database.
const LISTS_FOLDER: &str = "blocklists";
/// Everything else that earlier versions left there. Nothing in it is worth keeping.
const LEFTOVERS: [&str; 2] = ["endpoint.json", "logs"];

/// Moves the database and the block list copies from `legacy` into `data_dir`. Returns whether
/// anything was moved.
///
/// Nothing is moved when `data_dir` already has a database, when `legacy` has none, or when
/// `is_trusted` does not vouch for `legacy`: any user may have made a folder in `%ProgramData%`
/// first, and the service reads what it finds there as the system. Files are copied under a
/// temporary name and renamed into place, so a stop half way leaves no half database behind.
/// The old folder is cleaned up only after everything arrived.
pub(crate) fn move_data(
    legacy: &Path,
    data_dir: &Path,
    is_trusted: impl FnOnce(&Path) -> bool,
) -> io::Result<bool> {
    if data_dir.join("spiderred.db").exists() || !legacy.join("spiderred.db").is_file() {
        return Ok(false);
    }
    if !is_trusted(legacy) {
        tracing::warn!("the old data folder is not trusted, so its data was not moved");
        return Ok(false);
    }

    let mut copied = Vec::new();
    let lists = legacy.join(LISTS_FOLDER);
    if lists.is_dir() {
        std::fs::create_dir_all(data_dir.join(LISTS_FOLDER))?;
        for entry in std::fs::read_dir(&lists)?.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let to = data_dir.join(LISTS_FOLDER).join(entry.file_name());
                copied.push(copy_beside(&entry.path(), &to)?);
            }
        }
    }
    for name in DATABASE_FILES {
        let from = legacy.join(name);
        if from.is_file() {
            copied.push(copy_beside(&from, &data_dir.join(name))?);
        }
    }
    // Everything arrived. Now each file takes its real name, the database last.
    for (temporary, name) in &copied {
        std::fs::rename(temporary, name)?;
    }

    for name in DATABASE_FILES {
        remove_file_if_there(&legacy.join(name));
    }
    remove_file_if_there(&legacy.join(LEFTOVERS[0]));
    let _ = std::fs::remove_dir_all(legacy.join(LISTS_FOLDER));
    let _ = std::fs::remove_dir_all(legacy.join(LEFTOVERS[1]));
    // Only an empty folder goes. Something unknown inside it stays.
    let _ = std::fs::remove_dir(legacy);
    Ok(true)
}

/// Copies `from` to `to` with `.moving` added to its name. Gives back the two names.
fn copy_beside(from: &Path, to: &Path) -> io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let mut temporary = to.as_os_str().to_owned();
    temporary.push(".moving");
    let temporary = std::path::PathBuf::from(temporary);
    std::fs::copy(from, &temporary)?;
    Ok((temporary, to.to_path_buf()))
}

fn remove_file_if_there(path: &Path) {
    if let Err(error) = std::fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove a file of the old data folder");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Two folders for one test, removed at the end.
    struct Folders {
        root: PathBuf,
        legacy: PathBuf,
        data: PathBuf,
    }

    impl Folders {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "spiderred-legacy-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let (legacy, data) = (root.join("ProgramData"), root.join("install").join("data"));
            std::fs::create_dir_all(&legacy).unwrap();
            std::fs::create_dir_all(&data).unwrap();
            Self { root, legacy, data }
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn put(folder: &Path, name: &str, text: &str) {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name)).unwrap()
    }

    #[test]
    fn moves_the_database_and_the_lists_and_clears_the_old_folder() {
        let f = Folders::new();
        put(&f.legacy, "spiderred.db", "database");
        put(&f.legacy, "spiderred.db-wal", "wal");
        put(&f.legacy, "spiderred.db-shm", "shm");
        put(&f.legacy, "blocklists/a.txt", "list a");
        put(&f.legacy, "endpoint.json", "{}");
        put(&f.legacy, "logs/service.log", "log");

        assert!(move_data(&f.legacy, &f.data, |_| true).unwrap());

        assert_eq!(read(&f.data, "spiderred.db"), "database");
        assert_eq!(read(&f.data, "spiderred.db-wal"), "wal");
        assert_eq!(read(&f.data, "spiderred.db-shm"), "shm");
        assert_eq!(read(&f.data, "blocklists/a.txt"), "list a");
        assert!(!f.legacy.exists(), "the old folder is gone");
        let names: Vec<_> = std::fs::read_dir(&f.data)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.ends_with(".moving")),
            "{names:?}"
        );
    }

    #[test]
    fn leaves_an_existing_database_alone() {
        let f = Folders::new();
        put(&f.data, "spiderred.db", "new");
        put(&f.legacy, "spiderred.db", "old");

        assert!(!move_data(&f.legacy, &f.data, |_| true).unwrap());

        assert_eq!(read(&f.data, "spiderred.db"), "new");
        assert_eq!(read(&f.legacy, "spiderred.db"), "old");
    }

    #[test]
    fn does_nothing_when_there_is_nothing_to_move() {
        let f = Folders::new();
        assert!(!move_data(&f.legacy, &f.data, |_| true).unwrap());
        let missing = f.root.join("not-there");
        assert!(!move_data(&missing, &f.data, |_| true).unwrap());
    }

    #[test]
    fn does_not_trust_a_folder_that_is_not_vouched_for() {
        let f = Folders::new();
        put(&f.legacy, "spiderred.db", "planted");

        assert!(!move_data(&f.legacy, &f.data, |_| false).unwrap());

        assert!(!f.data.join("spiderred.db").exists());
        assert_eq!(read(&f.legacy, "spiderred.db"), "planted");
    }

    #[test]
    fn keeps_the_old_folder_when_something_unknown_is_in_it() {
        let f = Folders::new();
        put(&f.legacy, "spiderred.db", "database");
        put(&f.legacy, "notes.txt", "mine");

        assert!(move_data(&f.legacy, &f.data, |_| true).unwrap());

        assert_eq!(read(&f.legacy, "notes.txt"), "mine");
        assert!(!f.legacy.join("spiderred.db").exists());
    }

    #[test]
    fn leaves_no_database_behind_when_a_copy_fails() {
        let f = Folders::new();
        put(&f.legacy, "spiderred.db", "database");
        // A folder where the list copy should go makes the copy of the list fail.
        put(&f.legacy, "blocklists/a.txt", "list a");
        std::fs::create_dir_all(f.data.join("blocklists").join("a.txt.moving")).unwrap();

        assert!(move_data(&f.legacy, &f.data, |_| true).is_err());

        assert!(
            !f.data.join("spiderred.db").exists(),
            "not complete, so not named"
        );
        assert_eq!(read(&f.legacy, "spiderred.db"), "database");
    }
}
