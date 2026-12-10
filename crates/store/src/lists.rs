//! Block lists (ADR-033): what a person chose in the database, and the names in files.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use rusqlite::{Connection, Row, params};
use spiderred_core::blocklists::{SOURCES, source};
use spiderred_core::control::changes::UndoAction;

use crate::control::add_change;
use crate::error::StoreError;
use crate::store::Store;

/// What the database knows about one block list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockListRow {
    /// The list's id, from the catalog.
    pub id: String,
    /// The list is switched on.
    pub enabled: bool,
    /// The list only counts what it would have blocked.
    pub watch_only: bool,
    /// When the copy that is kept arrived. `None` when no copy came yet.
    pub updated: Option<Timestamp>,
    /// How many names the copy blocks.
    pub name_count: u64,
    /// How many names the copy lets through.
    pub exception_count: u64,
    /// How many lines of the copy were left out.
    pub skipped_lines: u64,
    /// How many lookups the list blocked since it was first used.
    pub blocked_lookups: u64,
    /// How many lookups it would have blocked while it only watched.
    pub would_block_lookups: u64,
}

/// What a new copy of a list says, to keep with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyCounts {
    /// How many names it blocks.
    pub names: u64,
    /// How many names it lets through.
    pub exceptions: u64,
    /// How many lines were left out.
    pub skipped: u64,
}

/// Where the names of the lists are kept.
///
/// A copy is named after the time it arrived (`<id>.<ms>.txt`) and is never overwritten. The
/// database says which time is current, so the file and the row cannot disagree.
#[derive(Debug)]
pub(crate) enum ListFiles {
    /// In files in this folder.
    Folder(PathBuf),
    /// In memory. For tests, and for a database that is in memory.
    Memory(Mutex<HashMap<(String, i64), String>>),
}

/// Makes the name of a half written file differ from every other one.
static NEXT_PART: AtomicU64 = AtomicU64::new(0);

impl ListFiles {
    pub(crate) fn beside(database: &Path) -> Self {
        let folder = database
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(
                || PathBuf::from("blocklists"),
                |parent| parent.join("blocklists"),
            );
        Self::Folder(folder)
    }

    pub(crate) fn in_memory() -> Self {
        Self::Memory(Mutex::new(HashMap::new()))
    }

    /// Writes the copy that arrived at `version_ms`.
    pub(crate) fn write(&self, id: &str, version_ms: i64, text: &str) -> Result<(), StoreError> {
        match self {
            Self::Folder(folder) => {
                std::fs::create_dir_all(folder)?;
                let target = folder.join(format!("{id}.{version_ms}.txt"));
                let part = NEXT_PART.fetch_add(1, Ordering::Relaxed);
                let partial = folder.join(format!(
                    "{id}.{version_ms}.{}-{part}.part",
                    std::process::id()
                ));
                let written = write_synced(&partial, text)
                    // One step, so a copy is never half written.
                    .and_then(|()| std::fs::rename(&partial, &target));
                if written.is_err() {
                    let _ = std::fs::remove_file(&partial);
                }
                Ok(written?)
            }
            Self::Memory(texts) => {
                texts
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert((id.to_owned(), version_ms), text.to_owned());
                Ok(())
            }
        }
    }

    /// The copy that arrived at `version_ms`. A copy from before the files carried the time in
    /// their name (`<id>.txt`) is found too.
    pub(crate) fn read(&self, id: &str, version_ms: i64) -> Result<Option<String>, StoreError> {
        match self {
            Self::Folder(folder) => {
                for name in [format!("{id}.{version_ms}.txt"), format!("{id}.txt")] {
                    match std::fs::read_to_string(folder.join(name)) {
                        Ok(text) => return Ok(Some(text)),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                Ok(None)
            }
            Self::Memory(texts) => Ok(texts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&(id.to_owned(), version_ms))
                .cloned()),
        }
    }

    /// Deletes every copy of `id` except the one of `keep_ms`, and half written files. Nothing
    /// depends on it: a file that stays is only wasted space.
    pub(crate) fn keep_only(&self, id: &str, keep_ms: Option<i64>) {
        match self {
            Self::Folder(folder) => {
                let keep = keep_ms.map(|ms| format!("{id}.{ms}.txt"));
                let prefix = format!("{id}.");
                let Ok(entries) = std::fs::read_dir(folder) else {
                    return;
                };
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let path = entry.path();
                    let ours = name.starts_with(&prefix)
                        && path.extension().is_some_and(|extension| {
                            extension.eq_ignore_ascii_case("txt")
                                || extension.eq_ignore_ascii_case("part")
                        });
                    if ours && keep.as_deref() != Some(name.as_str()) {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
            Self::Memory(texts) => texts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(other, version), _| other != id || Some(*version) == keep_ms),
        }
    }
}

fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Puts a row for every list of the catalog into the database, switched off, unless there is
/// one. Done once when the database is opened.
pub(crate) fn seed(connection: &Connection) -> Result<(), StoreError> {
    let mut insert = connection.prepare("INSERT OR IGNORE INTO block_lists (id) VALUES (?1)")?;
    for source in SOURCES {
        insert.execute([source.id])?;
    }
    Ok(())
}

const SELECT: &str = "SELECT id, enabled, watch_only, updated_ms, name_count, exception_count, skipped_lines, blocked_lookups, would_block_lookups FROM block_lists";

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn row_of(row: &Row<'_>) -> rusqlite::Result<(BlockListRow, Option<i64>)> {
    Ok((
        BlockListRow {
            id: row.get(0)?,
            enabled: row.get(1)?,
            watch_only: row.get(2)?,
            updated: None,
            name_count: count(row.get(4)?),
            exception_count: count(row.get(5)?),
            skipped_lines: count(row.get(6)?),
            blocked_lookups: count(row.get(7)?),
            would_block_lookups: count(row.get(8)?),
        },
        row.get(3)?,
    ))
}

fn finish(parts: (BlockListRow, Option<i64>)) -> Result<BlockListRow, StoreError> {
    let (mut row, updated_ms) = parts;
    row.updated = updated_ms
        .map(|ms| {
            Timestamp::from_millisecond(ms)
                .map_err(|_| StoreError::Corrupt(format!("{ms} is not a time")))
        })
        .transpose()?;
    Ok(row)
}

impl Store {
    /// Every list of the catalog, in the order of the catalog. A list that was never looked at
    /// is there too, switched off.
    pub fn block_lists(&self) -> Result<Vec<BlockListRow>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(SELECT)?;
        let mut rows = statement
            .query_map([], row_of)?
            .map(|row| finish(row?))
            .collect::<Result<Vec<_>, _>>()?;
        rows.retain(|row| source(&row.id).is_some());
        rows.sort_by_key(|row| SOURCES.iter().position(|source| source.id == row.id));
        Ok(rows)
    }

    /// One list, or `None` when the catalog has no such list.
    pub(crate) fn block_list(&self, id: &str) -> Result<Option<BlockListRow>, StoreError> {
        Ok(self.block_lists()?.into_iter().find(|row| row.id == id))
    }

    /// Switches a list on or off, or sets whether it only watches, and writes `text` to the
    /// list of changes when something differs. `None` when the catalog has no such list.
    pub fn update_block_list(
        &self,
        id: &str,
        enabled: Option<bool>,
        watch_only: Option<bool>,
        now: Timestamp,
        text: impl FnOnce(&BlockListRow, &BlockListRow) -> String,
    ) -> Result<Option<(BlockListRow, BlockListRow)>, StoreError> {
        let Some(before) = self.block_list(id)? else {
            return Ok(None);
        };
        let after = BlockListRow {
            enabled: enabled.unwrap_or(before.enabled),
            watch_only: watch_only.unwrap_or(before.watch_only),
            ..before.clone()
        };
        if after == before {
            return Ok(Some((before, after)));
        }
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        transaction.execute(
            "UPDATE block_lists SET enabled = ?2, watch_only = ?3 WHERE id = ?1",
            params![id, after.enabled, after.watch_only],
        )?;
        let undo = UndoAction::RestoreList {
            id: id.to_owned(),
            enabled: before.enabled,
            watch_only: before.watch_only,
        };
        add_change(&transaction, now, &text(&before, &after), Some(&undo))?;
        transaction.commit()?;
        Ok(Some((before, after)))
    }

    /// Keeps a new copy of a list: the cleaned text goes to a file named after `now`, and the
    /// counts and the time to the database, which decides which file is current. `None` when the
    /// catalog has no such list. When the file or the row cannot be written, the old copy stays.
    pub fn save_block_list(
        &self,
        id: &str,
        text: &str,
        counts: CopyCounts,
        now: Timestamp,
    ) -> Result<Option<BlockListRow>, StoreError> {
        let Some(before) = self.block_list(id)? else {
            return Ok(None);
        };
        // One save at a time, so that the file and the row are always of the same copy.
        let _saving = self
            .list_saves
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let version = now.as_millisecond();
        self.lists.write(id, version, text)?;
        let clamp = |count: u64| i64::try_from(count).unwrap_or(i64::MAX);
        let saved = self.connection().execute(
            "UPDATE block_lists SET updated_ms = ?2, name_count = ?3, exception_count = ?4, \
             skipped_lines = ?5 WHERE id = ?1",
            params![
                id,
                version,
                clamp(counts.names),
                clamp(counts.exceptions),
                clamp(counts.skipped)
            ],
        );
        if let Err(error) = saved {
            self.lists
                .keep_only(id, before.updated.map(Timestamp::as_millisecond));
            return Err(error.into());
        }
        self.lists.keep_only(id, Some(version));
        self.block_list(id)
    }

    /// The kept copy of a list, as the cleaned text. `None` when there is none.
    pub fn block_list_text(&self, id: &str) -> Result<Option<String>, StoreError> {
        let Some(updated) = self.block_list(id)?.and_then(|row| row.updated) else {
            return Ok(None);
        };
        self.lists.read(id, updated.as_millisecond())
    }

    /// Adds what the name filter did since the last time to the lists. Each item is a list id,
    /// the lookups it blocked and the lookups it would have blocked.
    pub fn add_list_hits(&self, hits: &[(String, u64, u64)]) -> Result<(), StoreError> {
        const ADD: &str = "UPDATE block_lists SET blocked_lookups = MIN(blocked_lookups + ?2, 9223372036854775807), would_block_lookups = MIN(would_block_lookups + ?3, 9223372036854775807) WHERE id = ?1";
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        {
            let mut statement = transaction.prepare_cached(ADD)?;
            for (id, blocked, would_block) in hits {
                let clamp = |count: &u64| i64::try_from(*count).unwrap_or(i64::MAX);
                statement.execute(params![id, clamp(blocked), clamp(would_block)])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::UndoOutcome;

    fn ts(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
    }

    const COUNTS: CopyCounts = CopyCounts {
        names: 3,
        exceptions: 1,
        skipped: 2,
    };

    #[test]
    fn lists_the_whole_catalog_switched_off_when_nothing_was_chosen() {
        let store = Store::open_in_memory().unwrap();
        let lists = store.block_lists().unwrap();
        let ids: Vec<&str> = lists.iter().map(|row| row.id.as_str()).collect();
        let catalog: Vec<&str> = SOURCES.iter().map(|source| source.id).collect();
        assert_eq!(ids, catalog);
        assert!(lists.iter().all(|row| !row.enabled && !row.watch_only));
        assert!(lists.iter().all(|row| row.updated.is_none()));
    }

    #[test]
    fn knows_nothing_of_a_list_that_is_not_in_the_catalog() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.block_list("nope").unwrap(), None);
        assert_eq!(
            store
                .update_block_list("nope", Some(true), None, ts(1), |_, _| String::new())
                .unwrap(),
            None
        );
        assert_eq!(
            store
                .save_block_list("nope", "a.example\n", COUNTS, ts(1))
                .unwrap(),
            None
        );
        assert_eq!(store.block_list_text("nope").unwrap(), None);
    }

    #[test]
    fn switches_a_list_on_and_writes_one_change() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[0].id;
        let (before, after) = store
            .update_block_list(id, Some(true), Some(true), ts(5), |_, after| {
                format!("List {} on", after.id)
            })
            .unwrap()
            .unwrap();
        assert!(!before.enabled);
        assert!(after.enabled && after.watch_only);
        assert!(store.block_list(id).unwrap().unwrap().enabled);
        let changes = store.list_changes().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].text, format!("List {id} on"));
        assert!(
            changes[0].can_undo,
            "the newest change to a list can be undone"
        );
    }

    #[test]
    fn undoes_a_list_that_was_switched_on_by_putting_the_old_choices_back() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[0].id;
        store
            .update_block_list(id, Some(true), Some(true), ts(5), |_, _| "on".to_owned())
            .unwrap();
        store
            .update_block_list(id, None, Some(false), ts(6), |_, _| "acts".to_owned())
            .unwrap();
        let newest = store.newest_undoable_change().unwrap().unwrap();
        assert!(matches!(
            store.undo_change(newest, ts(7), &[]).unwrap(),
            UndoOutcome::Undone { .. }
        ));
        let row = store.block_list(id).unwrap().unwrap();
        assert!(row.enabled && row.watch_only, "back to watching");
        let older = store.newest_undoable_change().unwrap().unwrap();
        store.undo_change(older, ts(8), &[]).unwrap();
        let row = store.block_list(id).unwrap().unwrap();
        assert!(!row.enabled && !row.watch_only, "back to off");
    }

    #[test]
    fn writes_no_change_when_nothing_differs() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[0].id;
        store
            .update_block_list(id, Some(false), None, ts(5), |_, _| "x".to_owned())
            .unwrap();
        assert!(store.list_changes().unwrap().is_empty());
    }

    #[test]
    fn keeps_a_copy_with_its_counts_and_time() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[0].id;
        let row = store
            .save_block_list(id, "a.example\nb.example\n", COUNTS, ts(9_000))
            .unwrap()
            .unwrap();
        assert_eq!(row.updated, Some(ts(9_000)));
        assert_eq!(
            (row.name_count, row.exception_count, row.skipped_lines),
            (3, 1, 2)
        );
        assert_eq!(
            store.block_list_text(id).unwrap().as_deref(),
            Some("a.example\nb.example\n")
        );
    }

    #[test]
    fn replaces_the_old_copy_with_a_new_one() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[1].id;
        store
            .save_block_list(id, "old.example\n", COUNTS, ts(1))
            .unwrap();
        store
            .save_block_list(id, "new.example\n", COUNTS, ts(2))
            .unwrap();
        assert_eq!(
            store.block_list_text(id).unwrap().as_deref(),
            Some("new.example\n")
        );
        assert_eq!(store.block_list(id).unwrap().unwrap().updated, Some(ts(2)));
    }

    #[test]
    fn has_no_text_before_a_copy_came() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.block_list_text(SOURCES[0].id).unwrap(), None);
    }

    #[test]
    fn adds_hits_to_the_lists_and_ignores_unknown_ones() {
        let store = Store::open_in_memory().unwrap();
        let id = SOURCES[0].id;
        store.block_lists().unwrap();
        store
            .add_list_hits(&[(id.to_owned(), 4, 1), ("gone".to_owned(), 9, 9)])
            .unwrap();
        store.add_list_hits(&[(id.to_owned(), 1, 2)]).unwrap();
        let row = store.block_list(id).unwrap().unwrap();
        assert_eq!((row.blocked_lookups, row.would_block_lookups), (5, 3));
    }

    /// A folder that is removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("spiderred-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }

        fn database(&self) -> PathBuf {
            self.0.join("spiderred.db")
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(self.0.join("blocklists"))
                .map(|entries| {
                    entries
                        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn keeps_the_old_copy_when_the_database_refuses_the_new_one() {
        let scratch = Scratch::new("lists-refused");
        let store = Store::open(&scratch.database()).unwrap();
        let id = SOURCES[0].id;
        store
            .save_block_list(id, "old.example\n", COUNTS, ts(1))
            .unwrap();
        store
            .connection()
            .execute_batch(
                "CREATE TRIGGER refuse BEFORE UPDATE ON block_lists \
                 BEGIN SELECT RAISE(ABORT, 'refused'); END",
            )
            .unwrap();

        let saved = store.save_block_list(id, "new.example\n", COUNTS, ts(2));

        assert!(saved.is_err());
        assert_eq!(
            store.block_list_text(id).unwrap().as_deref(),
            Some("old.example\n")
        );
        assert_eq!(store.block_list(id).unwrap().unwrap().updated, Some(ts(1)));
        assert_eq!(
            scratch.files(),
            [format!("{id}.1.txt")],
            "the new file is gone"
        );
    }

    #[test]
    fn never_mixes_two_copies_that_are_saved_at_the_same_time() {
        let scratch = Scratch::new("lists-race");
        let store = std::sync::Arc::new(Store::open(&scratch.database()).unwrap());
        let id = SOURCES[0].id;
        let big = |name: &str| format!("{name}.example\n").repeat(200_000);
        for round in 0..10 {
            let saves: Vec<_> = [("a", 1_u64), ("b", 2_u64)]
                .into_iter()
                .map(|(name, names)| {
                    let store = std::sync::Arc::clone(&store);
                    let text = big(name);
                    std::thread::spawn(move || {
                        let counts = CopyCounts {
                            names,
                            exceptions: 0,
                            skipped: 0,
                        };
                        store
                            .save_block_list(id, &text, counts, ts(1_000 + round))
                            .unwrap();
                    })
                })
                .collect();
            for save in saves {
                save.join().unwrap();
            }

            let text = store.block_list_text(id).unwrap().unwrap();
            let first = text.chars().next().unwrap();
            assert!(
                text.lines().all(|line| line.starts_with(first)),
                "round {round}: the copy is one writer's, not a mix"
            );
            let row = store.block_list(id).unwrap().unwrap();
            let expected = if first == 'a' { 1 } else { 2 };
            assert_eq!(
                row.name_count, expected,
                "round {round}: the counts are of that copy"
            );
        }
        assert_eq!(
            scratch.files().len(),
            1,
            "one copy stays: {:?}",
            scratch.files()
        );
    }

    #[test]
    fn reads_a_copy_that_was_kept_before_files_carried_a_time() {
        let scratch = Scratch::new("lists-legacy");
        let store = Store::open(&scratch.database()).unwrap();
        let id = SOURCES[0].id;
        store
            .save_block_list(id, "new.example\n", COUNTS, ts(5))
            .unwrap();
        let folder = scratch.0.join("blocklists");
        std::fs::remove_file(folder.join(format!("{id}.5.txt"))).unwrap();
        std::fs::write(folder.join(format!("{id}.txt")), "old.example\n").unwrap();

        assert_eq!(
            store.block_list_text(id).unwrap().as_deref(),
            Some("old.example\n")
        );
    }

    #[test]
    fn lists_the_catalog_without_writing() {
        let store = Store::open_in_memory().unwrap();
        store
            .connection()
            .pragma_update(None, "query_only", true)
            .unwrap();

        let lists = store.block_lists().unwrap();

        assert_eq!(lists.len(), SOURCES.len());
    }

    #[test]
    fn keeps_copies_in_files_beside_the_database() {
        let folder = std::env::temp_dir().join(format!("spiderred-lists-{}", std::process::id()));
        let database = folder.join("spiderred.db");
        let id = SOURCES[2].id;
        {
            let store = Store::open(&database).unwrap();
            store
                .save_block_list(id, "a.example\n", COUNTS, ts(1))
                .unwrap();
        }
        let file = folder.join("blocklists").join(format!("{id}.1.txt"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a.example\n");
        let leftovers = std::fs::read_dir(folder.join("blocklists"))
            .unwrap()
            .filter(|entry| {
                let name = entry.as_ref().unwrap().file_name();
                name.to_string_lossy().ends_with(".part")
            })
            .count();
        assert_eq!(leftovers, 0, "no half written file stays");
        let reopened = Store::open(&database).unwrap();
        assert_eq!(
            reopened.block_list_text(id).unwrap().as_deref(),
            Some("a.example\n")
        );
        drop(reopened);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
