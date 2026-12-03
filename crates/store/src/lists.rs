//! Block lists (ADR-033): what a person chose in the database, and the names in files.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use rusqlite::{Row, params};
use spiderred_core::blocklists::{SOURCES, source};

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
#[derive(Debug)]
pub(crate) enum ListFiles {
    /// In files in this folder.
    Folder(PathBuf),
    /// In memory. For tests, and for a database that is in memory.
    Memory(Mutex<HashMap<String, String>>),
}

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

    pub(crate) fn write(&self, id: &str, text: &str) -> Result<(), StoreError> {
        match self {
            Self::Folder(folder) => {
                std::fs::create_dir_all(folder)?;
                let target = folder.join(format!("{id}.txt"));
                let partial = folder.join(format!("{id}.txt.part"));
                let mut file = std::fs::File::create(&partial)?;
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
                drop(file);
                // Replacing the old copy in one step: a copy is never half written.
                std::fs::rename(&partial, &target)?;
                Ok(())
            }
            Self::Memory(texts) => {
                texts
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(id.to_owned(), text.to_owned());
                Ok(())
            }
        }
    }

    pub(crate) fn read(&self, id: &str) -> Result<Option<String>, StoreError> {
        match self {
            Self::Folder(folder) => match std::fs::read_to_string(folder.join(format!("{id}.txt")))
            {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.into()),
            },
            Self::Memory(texts) => Ok(texts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(id)
                .cloned()),
        }
    }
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
        let connection = self.connection();
        let mut insert =
            connection.prepare_cached("INSERT OR IGNORE INTO block_lists (id) VALUES (?1)")?;
        for source in SOURCES {
            insert.execute([source.id])?;
        }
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
    pub fn block_list(&self, id: &str) -> Result<Option<BlockListRow>, StoreError> {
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
        add_change(&transaction, now, &text(&before, &after), None)?;
        transaction.commit()?;
        Ok(Some((before, after)))
    }

    /// Keeps a new copy of a list: the cleaned text goes to its file, and the counts and the
    /// time to the database. `None` when the catalog has no such list. When the file cannot be
    /// written, the old copy stays.
    pub fn save_block_list(
        &self,
        id: &str,
        text: &str,
        counts: CopyCounts,
        now: Timestamp,
    ) -> Result<Option<BlockListRow>, StoreError> {
        if source(id).is_none() {
            return Ok(None);
        }
        self.block_lists()?;
        self.lists.write(id, text)?;
        let clamp = |count: u64| i64::try_from(count).unwrap_or(i64::MAX);
        self.connection().execute(
            "UPDATE block_lists SET updated_ms = ?2, name_count = ?3, exception_count = ?4, \
             skipped_lines = ?5 WHERE id = ?1",
            params![
                id,
                now.as_millisecond(),
                clamp(counts.names),
                clamp(counts.exceptions),
                clamp(counts.skipped)
            ],
        )?;
        self.block_list(id)
    }

    /// The kept copy of a list, as the cleaned text. `None` when there is none.
    pub fn block_list_text(&self, id: &str) -> Result<Option<String>, StoreError> {
        if source(id).is_none() {
            return Ok(None);
        }
        self.lists.read(id)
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
        assert!(!changes[0].can_undo);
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
        let file = folder.join("blocklists").join(format!("{id}.txt"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a.example\n");
        assert!(
            !folder
                .join("blocklists")
                .join(format!("{id}.txt.part"))
                .exists()
        );
        let reopened = Store::open(&database).unwrap();
        assert_eq!(
            reopened.block_list_text(id).unwrap().as_deref(),
            Some("a.example\n")
        );
        drop(reopened);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
