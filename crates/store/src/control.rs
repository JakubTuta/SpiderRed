//! Rules that block, the list of changes and the state of blocking (ADR-030).

use std::collections::HashMap;

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use spiderred_core::api::{
    Change, CreateRuleRequest, PauseReason, Rule, RuleAction, RuleMode, RuleSubject, RuleTiming,
    UpdateRuleRequest,
};
use spiderred_core::control::changes::{self, RuleSnapshot, UndoAction};
use spiderred_core::control::limits::MAX_CHANGES;
use spiderred_core::control::rules::{self, RuleCounts, RuleError};
use spiderred_core::model::DeviceId;

use crate::error::StoreError;
use crate::store::Store;

/// Unclean starts older than this are forgotten.
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// `SELECT` of every column of a rule, with `$tail` after it. A macro and not a function, so that
/// the statement is one fixed text and no SQL is put together at run time.
macro_rules! select_rules {
    ($tail:literal) => {
        concat!(
            "SELECT id, kind, program, device_id, action, mode, timing, until_ms, days, ",
            "start_minute, end_minute, enabled, created_ms, blocked_lookups, ",
            "would_block_lookups FROM rules ",
            $tail
        )
    };
}

const ALL_RULES: &str = select_rules!("ORDER BY id DESC");
const ONE_RULE: &str = select_rules!("WHERE id = ?1");

/// What came of making a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateOutcome {
    /// The rule exists now, and so does the entry in the list of changes.
    Created {
        /// The rule as saved.
        rule: Box<Rule>,
        /// The change that can undo it.
        change_id: i64,
    },
    /// The rule is about a device that does not exist, or that was merged into another one.
    UnknownDevice,
    /// There is a rule for this program already.
    ProgramHasRule,
    /// There is a rule that blocks the whole internet of this device already.
    DeviceHasRule,
    /// There are as many rules as are allowed.
    NoRoom(RuleError),
}

/// What came of changing a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatedRule {
    /// The rule before.
    pub before: Rule,
    /// The rule after.
    pub after: Rule,
    /// The change that can undo it. `None` when nothing changed.
    pub change_id: Option<i64>,
}

/// What came of undoing a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoOutcome {
    /// It was undone. `text` is what the change said.
    Undone {
        /// What the undone change said.
        text: String,
    },
    /// There is no such change.
    UnknownChange,
    /// The change is not the newest one that can be undone, or what it did cannot be taken back
    /// any more (the rule was changed in the meantime).
    NotUndoable,
}

/// Blocking is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseState {
    /// When the pause ends. `None` means when somebody switches blocking on.
    pub until: Option<Timestamp>,
    /// Why it is paused.
    pub reason: PauseReason,
}

impl Store {
    /// Every rule, newest first. `in_effect` is `false`: whether a rule applies now is for the
    /// caller to work out.
    pub fn list_rules(&self) -> Result<Vec<Rule>, StoreError> {
        read_rules(&self.read(), ALL_RULES, params![])
    }

    /// One rule, or `None` when there is no such rule.
    pub fn rule(&self, id: i64) -> Result<Option<Rule>, StoreError> {
        Ok(read_rules(&self.read(), ONE_RULE, params![id])?
            .into_iter()
            .next())
    }

    /// Whether any rule is about the device: a rule for the websites it asks for, or one that
    /// blocks all of its internet.
    #[cfg(test)]
    pub(crate) fn device_has_rules(&self, device: DeviceId) -> Result<bool, StoreError> {
        has_rules(&self.read(), device)
    }

    /// How many rules there are.
    pub fn rule_counts(&self) -> Result<RuleCounts, StoreError> {
        counts_in(&self.read())
    }

    /// Adds what the name filter did since the last time to the rules, in one transaction. Each
    /// item is a rule id, the lookups it blocked and the lookups it would have blocked. A rule
    /// that is gone is skipped.
    pub fn add_rule_hits(&self, hits: &[(i64, u64, u64)]) -> Result<(), StoreError> {
        const ADD: &str = "UPDATE rules SET blocked_lookups = MIN(blocked_lookups + ?2, 9223372036854775807), would_block_lookups = MIN(would_block_lookups + ?3, 9223372036854775807) WHERE id = ?1";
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

    /// Makes a rule and writes `text` to the list of changes, in one transaction.
    pub fn create_rule(
        &self,
        request: &CreateRuleRequest,
        now: Timestamp,
        text: &str,
    ) -> Result<CreateOutcome, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        if let Err(error) = rules::check_room(counts_in(&transaction)?, &request.subject) {
            return Ok(CreateOutcome::NoRoom(error));
        }
        match &request.subject {
            RuleSubject::Program { program } => {
                let taken = transaction
                    .query_row(
                        "SELECT 1 FROM rules WHERE kind = 'program' AND program = ?1",
                        [program],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if taken {
                    return Ok(CreateOutcome::ProgramHasRule);
                }
            }
            RuleSubject::Websites {
                device_id: Some(device),
                ..
            } => {
                if !device_exists(&transaction, *device)? {
                    return Ok(CreateOutcome::UnknownDevice);
                }
            }
            RuleSubject::Websites { .. } => {}
            RuleSubject::Device { device_id } => {
                if !device_exists(&transaction, *device_id)? {
                    return Ok(CreateOutcome::UnknownDevice);
                }
                if device_has_rule(&transaction, *device_id)? {
                    return Ok(CreateOutcome::DeviceHasRule);
                }
            }
        }
        let id = insert_rule(
            &transaction,
            None,
            &Fields {
                subject: &request.subject,
                action: request.action,
                mode: request.mode,
                timing: &request.timing,
                enabled: true,
            },
            now.as_millisecond(),
        )?;
        let change_id = add_change(
            &transaction,
            now,
            text,
            Some(&UndoAction::RemoveRule { id }),
        )?;
        let rule = read_rules(&transaction, ONE_RULE, params![id])?
            .into_iter()
            .next()
            .ok_or_else(|| StoreError::Corrupt("a new rule is missing".to_owned()))?;
        transaction.commit()?;
        Ok(CreateOutcome::Created {
            rule: Box::new(rule),
            change_id,
        })
    }

    /// Changes the fields of a rule that `change` has, and writes `text` to the list of changes.
    /// `Ok(None)` means there is no such rule. When nothing differs, nothing is written.
    pub fn update_rule(
        &self,
        id: i64,
        change: &UpdateRuleRequest,
        now: Timestamp,
        text: &str,
    ) -> Result<Option<UpdatedRule>, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let Some(before) = read_rules(&transaction, ONE_RULE, params![id])?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let mut after = before.clone();
        if let Some(enabled) = change.enabled {
            after.enabled = enabled;
        }
        if let Some(mode) = change.mode {
            after.mode = mode;
        }
        if let Some(timing) = &change.timing {
            after.timing = timing.clone();
        }
        if after == before {
            return Ok(Some(UpdatedRule {
                before,
                after,
                change_id: None,
            }));
        }
        write_fields(&transaction, id, after.enabled, after.mode, &after.timing)?;
        let undo = UndoAction::RestoreFields {
            id,
            enabled: before.enabled,
            mode: before.mode,
            timing: before.timing.clone(),
        };
        let change_id = add_change(&transaction, now, text, Some(&undo))?;
        transaction.commit()?;
        Ok(Some(UpdatedRule {
            before,
            after,
            change_id: Some(change_id),
        }))
    }

    /// Removes a rule and writes `text` to the list of changes. `Ok(None)` means there is no such
    /// rule. Answers the rule as it was.
    pub fn delete_rule(
        &self,
        id: i64,
        now: Timestamp,
        text: &str,
    ) -> Result<Option<Rule>, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let Some(rule) = read_rules(&transaction, ONE_RULE, params![id])?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        transaction.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        let undo = UndoAction::RestoreRule {
            rule: RuleSnapshot {
                id: rule.id,
                subject: rule.subject.clone(),
                action: rule.action,
                mode: rule.mode,
                timing: rule.timing.clone(),
                enabled: rule.enabled,
                created_at: rule.created_at,
            },
        };
        add_change(&transaction, now, text, Some(&undo))?;
        transaction.commit()?;
        Ok(Some(rule))
    }

    /// Writes a change that cannot be undone, for example a pause. Answers its id.
    pub fn record_change(&self, now: Timestamp, text: &str) -> Result<i64, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let id = add_change(&transaction, now, text, None)?;
        transaction.commit()?;
        Ok(id)
    }

    /// The last changes, newest first. The newest one that can be undone says so.
    pub fn list_changes(&self) -> Result<Vec<Change>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT id, at_ms, text, undo IS NOT NULL FROM changes ORDER BY id DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        let mut items = Vec::new();
        let mut found = false;
        for row in rows {
            let (id, at_ms, text, undoable) = row?;
            let can_undo = undoable && !found;
            found |= undoable;
            items.push(Change {
                id,
                at: timestamp(at_ms)?,
                text,
                can_undo,
            });
        }
        Ok(items)
    }

    /// The id of the newest change that can be undone.
    pub fn newest_undoable_change(&self) -> Result<Option<i64>, StoreError> {
        newest_undoable(&self.read())
    }

    /// Takes back the change `id`, which must be the newest one that can be undone, and writes
    /// that to the list of changes. A change that cannot be taken back any more is marked so
    /// and the next one becomes the newest.
    ///
    /// `protected` are the devices that must never get a rule that blocks all of their
    /// internet: the router and this PC. A rule for one of them is not put back.
    pub fn undo_change(
        &self,
        id: i64,
        now: Timestamp,
        protected: &[DeviceId],
    ) -> Result<UndoOutcome, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let row: Option<(String, Option<String>)> = transaction
            .query_row(
                "SELECT text, undo FROM changes WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((text, undo)) = row else {
            return Ok(UndoOutcome::UnknownChange);
        };
        let Some(undo) = undo else {
            return Ok(UndoOutcome::NotUndoable);
        };
        if newest_undoable(&transaction)? != Some(id) {
            return Ok(UndoOutcome::NotUndoable);
        }
        let action: UndoAction = serde_json::from_str(&undo)
            .map_err(|error| StoreError::Corrupt(format!("an undo is not readable: {error}")))?;
        let done = apply_undo(&transaction, &action, protected)?;
        transaction.execute("UPDATE changes SET undo = NULL WHERE id = ?1", [id])?;
        let outcome = if done {
            add_change(&transaction, now, &changes::undone(&text), None)?;
            UndoOutcome::Undone { text }
        } else {
            UndoOutcome::NotUndoable
        };
        transaction.commit()?;
        Ok(outcome)
    }

    /// Whether blocking is paused, and until when. A pause that has run out is still answered:
    /// the caller decides, because it knows the time.
    pub fn pause_state(&self) -> Result<Option<PauseState>, StoreError> {
        let row: (bool, Option<i64>, Option<String>) = self.read().query_row(
            "SELECT paused, paused_until_ms, pause_reason FROM blocking_state WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let (paused, until_ms, reason) = row;
        if !paused {
            return Ok(None);
        }
        let reason = match reason.as_deref() {
            Some("crashes") => PauseReason::Crashes,
            _ => PauseReason::User,
        };
        let until = until_ms.map(timestamp).transpose()?;
        Ok(Some(PauseState { until, reason }))
    }

    /// Pauses blocking, or with `None` ends the pause.
    pub fn set_pause(&self, pause: Option<PauseState>) -> Result<(), StoreError> {
        let (paused, until_ms, reason) = match pause {
            None => (false, None, None),
            Some(state) => (
                true,
                state.until.map(Timestamp::as_millisecond),
                Some(match state.reason {
                    PauseReason::User => "user",
                    PauseReason::Crashes => "crashes",
                }),
            ),
        };
        self.connection().execute(
            "UPDATE blocking_state SET paused = ?1, paused_until_ms = ?2, pause_reason = ?3 \
             WHERE id = 1",
            params![paused, until_ms, reason],
        )?;
        Ok(())
    }

    /// Marks that the service is running. Answers the times of the starts that followed a stop
    /// without warning in the last day, this one included when the last run was not stopped
    /// cleanly.
    pub fn begin_run(&self, now: Timestamp) -> Result<Vec<Timestamp>, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let was_running: bool = transaction.query_row(
            "SELECT running FROM blocking_state WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        let now_ms = now.as_millisecond();
        if was_running {
            transaction.execute(
                "INSERT OR IGNORE INTO unclean_starts (at_ms) VALUES (?1)",
                [now_ms],
            )?;
        }
        transaction.execute("UPDATE blocking_state SET running = 1 WHERE id = 1", [])?;
        transaction.execute(
            "DELETE FROM unclean_starts WHERE at_ms < ?1",
            [now_ms.saturating_sub(DAY_MS)],
        )?;
        let starts = {
            let mut statement =
                transaction.prepare("SELECT at_ms FROM unclean_starts ORDER BY at_ms")?;
            statement
                .query_map([], |row| row.get::<_, i64>(0))?
                .map(|ms| ms.map_err(StoreError::from).and_then(timestamp))
                .collect::<Result<Vec<_>, _>>()?
        };
        transaction.commit()?;
        Ok(starts)
    }

    /// Marks that the service stopped on purpose.
    pub fn end_run(&self) -> Result<(), StoreError> {
        self.connection()
            .execute("UPDATE blocking_state SET running = 0 WHERE id = 1", [])?;
        Ok(())
    }

    /// Remembers program files, as pairs of program name and path. A pair that is known is left
    /// as it is.
    pub fn add_program_paths(
        &self,
        paths: &[(String, String)],
        now: Timestamp,
    ) -> Result<(), StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        {
            let mut insert = transaction.prepare_cached(
                "INSERT OR IGNORE INTO program_paths (name, path, seen_ms) VALUES (?1, ?2, ?3)",
            )?;
            for (name, path) in paths {
                insert.execute(params![name.to_lowercase(), path, now.as_millisecond()])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Every remembered program file as a pair of program name (lower case) and path, oldest
    /// first within a name.
    pub fn program_paths(&self) -> Result<Vec<(String, String)>, StoreError> {
        let connection = self.read();
        let mut statement = connection
            .prepare_cached("SELECT name, path FROM program_paths ORDER BY name, seen_ms, path")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// Moves the rules of the device `other` to the device `keep`, when two devices are merged.
pub(crate) fn move_rules(
    transaction: &Transaction<'_>,
    keep: DeviceId,
    other: DeviceId,
) -> Result<(), StoreError> {
    // A device has one rule that blocks all of its internet. The one of `keep` stays, so the
    // one of `other` would be a second one: it is dropped.
    if device_has_rule(transaction, keep.0)? {
        transaction.execute(
            "DELETE FROM rules WHERE kind = 'device' AND device_id = ?1",
            [other.0],
        )?;
    }
    transaction.execute(
        "UPDATE rules SET device_id = ?1 WHERE device_id = ?2",
        params![keep.0, other.0],
    )?;
    Ok(())
}

fn newest_undoable(connection: &Connection) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT id FROM changes WHERE undo IS NOT NULL ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

/// Adds an entry to the list of changes and forgets the ones beyond the last [`MAX_CHANGES`].
pub(crate) fn add_change(
    transaction: &Transaction<'_>,
    now: Timestamp,
    text: &str,
    undo: Option<&UndoAction>,
) -> Result<i64, StoreError> {
    let undo = undo
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| StoreError::Corrupt(format!("an undo cannot be written: {error}")))?;
    transaction.execute(
        "INSERT INTO changes (at_ms, text, undo) VALUES (?1, ?2, ?3)",
        params![now.as_millisecond(), text, undo],
    )?;
    let id = transaction.last_insert_rowid();
    transaction.execute(
        "DELETE FROM changes WHERE id NOT IN (SELECT id FROM changes ORDER BY id DESC LIMIT ?1)",
        [i64::try_from(MAX_CHANGES).unwrap_or(i64::MAX)],
    )?;
    Ok(id)
}

/// Does what an undo says. `false` when it cannot be done any more.
fn apply_undo(
    transaction: &Transaction<'_>,
    action: &UndoAction,
    protected: &[DeviceId],
) -> Result<bool, StoreError> {
    match action {
        UndoAction::RemoveRule { id } => {
            // A rule that is gone already is as good as removed.
            transaction.execute("DELETE FROM rules WHERE id = ?1", [id])?;
            Ok(true)
        }
        UndoAction::RestoreRule { rule } => {
            if exists(transaction, "SELECT 1 FROM rules WHERE id = ?1", rule.id)? {
                return Ok(false);
            }
            // Rules were made since, so there may be no room for this one any more.
            if rules::check_room(counts_in(transaction)?, &rule.subject).is_err() {
                return Ok(false);
            }
            match &rule.subject {
                RuleSubject::Program { program } => {
                    let taken = transaction
                        .query_row(
                            "SELECT 1 FROM rules WHERE kind = 'program' AND program = ?1",
                            [program],
                            |_| Ok(()),
                        )
                        .optional()?
                        .is_some();
                    if taken {
                        return Ok(false);
                    }
                }
                RuleSubject::Websites {
                    device_id: Some(device),
                    ..
                } => {
                    if !device_exists(transaction, *device)? {
                        return Ok(false);
                    }
                }
                RuleSubject::Websites { .. } => {}
                RuleSubject::Device { device_id } => {
                    if protected.contains(&DeviceId(*device_id))
                        || !device_exists(transaction, *device_id)?
                        || device_has_rule(transaction, *device_id)?
                    {
                        return Ok(false);
                    }
                }
            }
            insert_rule(
                transaction,
                Some(rule.id),
                &Fields {
                    subject: &rule.subject,
                    action: rule.action,
                    mode: rule.mode,
                    timing: &rule.timing,
                    enabled: rule.enabled,
                },
                rule.created_at.as_millisecond(),
            )?;
            Ok(true)
        }
        UndoAction::RestoreList {
            id,
            enabled,
            watch_only,
        } => {
            let changed = transaction.execute(
                "UPDATE block_lists SET enabled = ?2, watch_only = ?3 WHERE id = ?1",
                params![id, enabled, watch_only],
            )?;
            Ok(changed > 0)
        }
        UndoAction::RestoreFields {
            id,
            enabled,
            mode,
            timing,
        } => {
            if !exists(transaction, "SELECT 1 FROM rules WHERE id = ?1", *id)? {
                return Ok(false);
            }
            write_fields(transaction, *id, *enabled, *mode, timing)?;
            Ok(true)
        }
    }
}

/// Whether any rule is about the device: a rule for all of its internet or for its websites.
pub(crate) fn has_rules(connection: &Connection, device: DeviceId) -> Result<bool, StoreError> {
    exists(
        connection,
        "SELECT 1 FROM rules WHERE device_id = ?1",
        device.0,
    )
}

fn counts_in(connection: &Connection) -> Result<RuleCounts, StoreError> {
    let (total, programs, devices): (i64, i64, i64) = connection.query_row(
        "SELECT COUNT(*), COUNT(program), COALESCE(SUM(kind = 'device'), 0) FROM rules",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(RuleCounts {
        total: usize::try_from(total).unwrap_or(usize::MAX),
        programs: usize::try_from(programs).unwrap_or(usize::MAX),
        devices: usize::try_from(devices).unwrap_or(usize::MAX),
    })
}

fn exists(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, [id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Whether the device has a rule that blocks all of its internet.
fn device_has_rule(connection: &Connection, id: i64) -> Result<bool, StoreError> {
    exists(
        connection,
        "SELECT 1 FROM rules WHERE kind = 'device' AND device_id = ?1",
        id,
    )
}

fn device_exists(connection: &Connection, id: i64) -> Result<bool, StoreError> {
    exists(
        connection,
        "SELECT 1 FROM devices WHERE id = ?1 AND merged_into IS NULL",
        id,
    )
}

/// What a rule is made of, apart from its id and the time it was made.
struct Fields<'a> {
    subject: &'a RuleSubject,
    action: RuleAction,
    mode: RuleMode,
    timing: &'a RuleTiming,
    enabled: bool,
}

fn insert_rule(
    transaction: &Transaction<'_>,
    id: Option<i64>,
    fields: &Fields<'_>,
    created_ms: i64,
) -> Result<i64, StoreError> {
    let (kind, program, device_id, names): (&str, Option<&str>, Option<i64>, &[String]) =
        match fields.subject {
            RuleSubject::Program { program } => ("program", Some(program), None, &[]),
            RuleSubject::Websites { names, device_id } => ("websites", None, *device_id, names),
            RuleSubject::Device { device_id } => ("device", None, Some(*device_id), &[]),
        };
    let (timing, until_ms, days, start, end) = timing_columns(fields.timing);
    transaction.execute(
        "INSERT INTO rules (id, kind, program, device_id, action, mode, timing, until_ms, days, \
         start_minute, end_minute, enabled, created_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            id,
            kind,
            program,
            device_id,
            action_text(fields.action),
            mode_text(fields.mode),
            timing,
            until_ms,
            days,
            start,
            end,
            fields.enabled,
            created_ms,
        ],
    )?;
    let id = transaction.last_insert_rowid();
    let mut insert_name = transaction
        .prepare_cached("INSERT INTO rule_names (rule_id, position, name) VALUES (?1, ?2, ?3)")?;
    for (position, name) in names.iter().enumerate() {
        insert_name.execute(params![id, i64::try_from(position).unwrap_or(0), name])?;
    }
    Ok(id)
}

fn write_fields(
    transaction: &Transaction<'_>,
    id: i64,
    enabled: bool,
    mode: RuleMode,
    timing: &RuleTiming,
) -> Result<(), StoreError> {
    let (timing, until_ms, days, start, end) = timing_columns(timing);
    transaction.execute(
        "UPDATE rules SET enabled = ?2, mode = ?3, timing = ?4, until_ms = ?5, days = ?6, \
         start_minute = ?7, end_minute = ?8 WHERE id = ?1",
        params![
            id,
            enabled,
            mode_text(mode),
            timing,
            until_ms,
            days,
            start,
            end
        ],
    )?;
    Ok(())
}

type TimingColumns = (
    &'static str,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

fn timing_columns(timing: &RuleTiming) -> TimingColumns {
    match timing {
        RuleTiming::Always => ("always", None, None, None, None),
        RuleTiming::Until { until } => ("until", Some(until.as_millisecond()), None, None, None),
        RuleTiming::Weekly {
            days,
            start_minute,
            end_minute,
        } => (
            "weekly",
            None,
            Some(i64::from(*days)),
            Some(i64::from(*start_minute)),
            Some(i64::from(*end_minute)),
        ),
    }
}

const fn action_text(action: RuleAction) -> &'static str {
    match action {
        RuleAction::Block => "block",
        RuleAction::Allow => "allow",
    }
}

const fn mode_text(mode: RuleMode) -> &'static str {
    match mode {
        RuleMode::Enforce => "enforce",
        RuleMode::WatchOnly => "watch_only",
    }
}

/// A row of `rules`, before the website names are added.
struct RuleRow {
    id: i64,
    kind: String,
    program: Option<String>,
    device_id: Option<i64>,
    action: String,
    mode: String,
    timing: String,
    until_ms: Option<i64>,
    days: Option<i64>,
    start_minute: Option<i64>,
    end_minute: Option<i64>,
    enabled: bool,
    created_ms: i64,
    blocked_lookups: i64,
    would_block_lookups: i64,
}

fn rule_row(row: &Row<'_>) -> rusqlite::Result<RuleRow> {
    Ok(RuleRow {
        id: row.get(0)?,
        kind: row.get(1)?,
        program: row.get(2)?,
        device_id: row.get(3)?,
        action: row.get(4)?,
        mode: row.get(5)?,
        timing: row.get(6)?,
        until_ms: row.get(7)?,
        days: row.get(8)?,
        start_minute: row.get(9)?,
        end_minute: row.get(10)?,
        enabled: row.get(11)?,
        created_ms: row.get(12)?,
        blocked_lookups: row.get(13)?,
        would_block_lookups: row.get(14)?,
    })
}

/// Reads rules with `sql`, one of the `select_rules!` statements. A row that cannot be understood
/// is left out and logged: one bad rule must not take every other rule with it.
fn read_rules(
    connection: &Connection,
    sql: &str,
    parameters: impl rusqlite::Params,
) -> Result<Vec<Rule>, StoreError> {
    let rows = {
        let mut statement = connection.prepare_cached(sql)?;
        statement
            .query_map(parameters, rule_row)?
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut names: HashMap<i64, Vec<String>> = HashMap::new();
    if rows.iter().any(|row| row.kind == "websites") {
        let mut statement = connection
            .prepare_cached("SELECT rule_id, name FROM rule_names ORDER BY rule_id, position")?;
        for pair in statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))? {
            let (id, name) = pair?;
            names.entry(id).or_default().push(name);
        }
    }
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let names = names.remove(&row.id).unwrap_or_default();
            match rule_from_row(&row, names) {
                Ok(rule) => Some(rule),
                Err(error) => {
                    tracing::warn!(%error, rule = row.id, "a rule cannot be read; it is left out");
                    None
                }
            }
        })
        .collect())
}

fn rule_from_row(row: &RuleRow, names: Vec<String>) -> Result<Rule, StoreError> {
    let corrupt = |what: &str| StoreError::Corrupt(format!("rule {}: {what}", row.id));
    let subject = match row.kind.as_str() {
        "program" => RuleSubject::Program {
            program: row.program.clone().ok_or_else(|| corrupt("no program"))?,
        },
        "websites" => RuleSubject::Websites {
            names,
            device_id: row.device_id,
        },
        "device" => RuleSubject::Device {
            device_id: row.device_id.ok_or_else(|| corrupt("no device"))?,
        },
        _ => return Err(corrupt("unknown kind")),
    };
    let action = match row.action.as_str() {
        "block" => RuleAction::Block,
        "allow" => RuleAction::Allow,
        _ => return Err(corrupt("unknown action")),
    };
    let mode = match row.mode.as_str() {
        "enforce" => RuleMode::Enforce,
        "watch_only" => RuleMode::WatchOnly,
        _ => return Err(corrupt("unknown mode")),
    };
    let minute = |value: Option<i64>| {
        value
            .and_then(|value| u16::try_from(value).ok())
            .ok_or_else(|| corrupt("bad time of day"))
    };
    let timing = match row.timing.as_str() {
        "always" => RuleTiming::Always,
        "until" => RuleTiming::Until {
            until: timestamp(row.until_ms.ok_or_else(|| corrupt("no end"))?)?,
        },
        "weekly" => RuleTiming::Weekly {
            days: row
                .days
                .and_then(|days| u8::try_from(days).ok())
                .ok_or_else(|| corrupt("bad days"))?,
            start_minute: minute(row.start_minute)?,
            end_minute: minute(row.end_minute)?,
        },
        _ => return Err(corrupt("unknown timing")),
    };
    Ok(Rule {
        id: row.id,
        subject,
        action,
        mode,
        timing,
        enabled: row.enabled,
        in_effect: false,
        created_at: timestamp(row.created_ms)?,
        blocked_lookups: u64::try_from(row.blocked_lookups).unwrap_or(0),
        would_block_lookups: u64::try_from(row.would_block_lookups).unwrap_or(0),
    })
}

fn timestamp(ms: i64) -> Result<Timestamp, StoreError> {
    Timestamp::from_millisecond(ms).map_err(|_| StoreError::Corrupt(format!("{ms} is not a time")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spiderred_core::devices::Sighting;
    use spiderred_core::model::MacAddress;

    fn ts(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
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

    fn websites(names: &[&str], device_id: Option<i64>) -> CreateRuleRequest {
        CreateRuleRequest {
            subject: RuleSubject::Websites {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                device_id,
            },
            action: RuleAction::Block,
            mode: RuleMode::WatchOnly,
            timing: RuleTiming::Weekly {
                days: 0b001_1111,
                start_minute: 22 * 60,
                end_minute: 7 * 60,
            },
        }
    }

    fn created(outcome: CreateOutcome) -> (Rule, i64) {
        match outcome {
            CreateOutcome::Created { rule, change_id } => (*rule, change_id),
            other => panic!("expected a rule, got {other:?}"),
        }
    }

    const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
    const PHONE_B: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

    fn store_with_two_phones() -> Store {
        let store = Store::open_in_memory().unwrap();
        let seen = |mac| Sighting {
            mac,
            ips: vec![],
            confirmed: true,
            is_this_pc: false,
        };
        store
            .record_sightings(&[seen(PHONE), seen(PHONE_B)], ts(1_000))
            .unwrap();
        store
    }

    #[test]
    fn saves_a_rule_about_a_program_and_reads_it_back() {
        let store = Store::open_in_memory().unwrap();
        let (rule, change_id) = created(
            store
                .create_rule(&program("chrome"), ts(5_000), "Blocked chrome.")
                .unwrap(),
        );
        assert_eq!(rule.subject, program("chrome").subject);
        assert!(rule.enabled && !rule.in_effect);
        assert_eq!(rule.created_at, ts(5_000));
        assert_eq!(store.rule(rule.id).unwrap(), Some(rule.clone()));
        assert_eq!(store.list_rules().unwrap(), vec![rule]);
        assert_eq!(store.newest_undoable_change().unwrap(), Some(change_id));
        assert_eq!(
            store.rule_counts().unwrap(),
            RuleCounts {
                total: 1,
                programs: 1,
                devices: 0
            }
        );
    }

    fn device(id: i64) -> CreateRuleRequest {
        CreateRuleRequest {
            subject: RuleSubject::Device { device_id: id },
            action: RuleAction::Block,
            mode: RuleMode::Enforce,
            timing: RuleTiming::Always,
        }
    }

    #[test]
    fn leaves_out_a_rule_it_cannot_read_and_keeps_the_others() {
        let store = store_with_two_phones();
        let (first, _) = created(store.create_rule(&program("chrome"), ts(1), "a").unwrap());
        let (second, _) = created(store.create_rule(&device(2), ts(2), "b").unwrap());
        // A time that is no time at all, as a hand-edited or damaged file could hold.
        store
            .connection()
            .execute(
                "UPDATE rules SET created_ms = ?1 WHERE id = ?2",
                params![i64::MAX, first.id],
            )
            .unwrap();

        let rules = store.list_rules().unwrap();

        assert_eq!(
            rules.iter().map(|rule| rule.id).collect::<Vec<_>>(),
            [second.id]
        );
        assert!(store.rule(first.id).unwrap().is_none());
    }

    #[test]
    fn saves_a_rule_for_a_device_and_gives_a_device_one_rule() {
        let store = store_with_two_phones();
        let (rule, change_id) = created(
            store
                .create_rule(&device(2), ts(5_000), "Blocked.")
                .unwrap(),
        );
        assert_eq!(rule.subject, RuleSubject::Device { device_id: 2 });
        assert_eq!(store.rule(rule.id).unwrap(), Some(rule.clone()));
        let counts = store.rule_counts().unwrap();
        assert_eq!((counts.total, counts.programs, counts.devices), (1, 0, 1));
        assert!(store.device_has_rules(DeviceId(2)).unwrap());
        assert!(!store.device_has_rules(DeviceId(3)).unwrap());
        assert_eq!(
            store.create_rule(&device(2), ts(6_000), "Again.").unwrap(),
            CreateOutcome::DeviceHasRule
        );
        assert_eq!(
            store.create_rule(&device(99), ts(6_000), "Who?").unwrap(),
            CreateOutcome::UnknownDevice
        );
        store.undo_change(change_id, ts(7_000), &[]).unwrap();
        assert!(store.rule(rule.id).unwrap().is_none());
    }

    #[test]
    fn brings_back_a_removed_device_rule_with_its_id() {
        let store = store_with_two_phones();
        let (rule, _) = created(store.create_rule(&device(2), ts(1), "Blocked.").unwrap());
        store.delete_rule(rule.id, ts(2), "Removed.").unwrap();
        assert!(!store.device_has_rules(DeviceId(2)).unwrap());
        let newest = store.newest_undoable_change().unwrap().unwrap();
        assert!(matches!(
            store.undo_change(newest, ts(3), &[]).unwrap(),
            UndoOutcome::Undone { .. }
        ));
        assert_eq!(store.rule(rule.id).unwrap(), Some(rule));
    }

    #[test]
    fn merging_two_devices_keeps_one_device_rule() {
        let store = store_with_two_phones();
        created(store.create_rule(&device(1), ts(1), "a").unwrap());
        created(store.create_rule(&device(2), ts(2), "b").unwrap());
        store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();
        let rules = store.list_rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].subject, RuleSubject::Device { device_id: 1 });
    }

    #[test]
    fn a_standard_user_cannot_merge_devices_that_have_rules() {
        let store = store_with_two_phones();
        created(store.create_rule(&device(2), ts(1), "b").unwrap());

        assert_eq!(
            store
                .merge_devices(DeviceId(1), DeviceId(2), false)
                .unwrap(),
            crate::MergeOutcome::NeedsAdmin
        );

        let rules = store.list_rules().unwrap();
        assert_eq!(rules[0].subject, RuleSubject::Device { device_id: 2 });
        assert!(
            store
                .merge_devices(DeviceId(2), DeviceId(1), false)
                .unwrap()
                == crate::MergeOutcome::NeedsAdmin,
            "also when the device with the rule is the one that is kept"
        );
    }

    #[test]
    fn a_standard_user_can_merge_devices_that_have_no_rules() {
        let store = store_with_two_phones();

        let outcome = store
            .merge_devices(DeviceId(1), DeviceId(2), false)
            .unwrap();

        assert!(matches!(
            outcome,
            crate::MergeOutcome::Merged {
                rules_moved: false,
                ..
            }
        ));
    }

    #[test]
    fn says_when_a_merge_moved_rules() {
        let store = store_with_two_phones();
        created(store.create_rule(&device(2), ts(1), "b").unwrap());

        let outcome = store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();

        assert!(matches!(
            outcome,
            crate::MergeOutcome::Merged {
                rules_moved: true,
                ..
            }
        ));
    }

    #[test]
    fn refuses_a_rule_when_there_are_as_many_as_are_allowed() {
        let store = store_with_two_phones();
        for number in 0..spiderred_core::control::limits::MAX_PROGRAM_RULES {
            created(
                store
                    .create_rule(&program(&format!("program{number}")), ts(1), "a")
                    .unwrap(),
            );
        }

        let outcome = store
            .create_rule(&program("one-too-many"), ts(2), "a")
            .unwrap();

        assert!(matches!(
            outcome,
            CreateOutcome::NoRoom(RuleError::TooManyProgramRules)
        ));
        assert_eq!(
            store.rule_counts().unwrap().programs,
            spiderred_core::control::limits::MAX_PROGRAM_RULES
        );
    }

    #[test]
    fn does_not_put_a_rule_back_when_there_is_no_room_for_it_any_more() {
        let store = store_with_two_phones();
        for number in 0..spiderred_core::control::limits::MAX_PROGRAM_RULES {
            created(
                store
                    .create_rule(&program(&format!("program{number}")), ts(1), "a")
                    .unwrap(),
            );
        }
        let snapshot = RuleSnapshot {
            id: 9_999,
            subject: RuleSubject::Program {
                program: "chrome".to_owned(),
            },
            action: RuleAction::Block,
            mode: RuleMode::Enforce,
            timing: RuleTiming::Always,
            enabled: true,
            created_at: ts(1),
        };
        let mut connection = store.connection();
        let transaction = connection.transaction().unwrap();

        let done = apply_undo(
            &transaction,
            &UndoAction::RestoreRule { rule: snapshot },
            &[],
        );

        assert!(!done.unwrap());
        assert!(
            read_rules(&transaction, ONE_RULE, params![9_999])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn does_not_put_back_a_rule_for_a_device_that_must_never_be_blocked() {
        let store = store_with_two_phones();
        let (rule, _) = created(store.create_rule(&device(2), ts(1), "b").unwrap());
        store.delete_rule(rule.id, ts(2), "Removed.").unwrap();
        let undo = store.newest_undoable_change().unwrap().unwrap();

        // Device 2 became the router, or this PC, after the rule was removed.
        assert_eq!(
            store.undo_change(undo, ts(3), &[DeviceId(2)]).unwrap(),
            UndoOutcome::NotUndoable
        );
        assert_eq!(store.rule(rule.id).unwrap(), None);
    }

    #[test]
    fn merging_moves_the_device_rule_of_the_other_device() {
        let store = store_with_two_phones();
        created(store.create_rule(&device(2), ts(1), "b").unwrap());
        store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();
        let rules = store.list_rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].subject, RuleSubject::Device { device_id: 1 });
    }

    #[test]
    fn saves_a_rule_about_websites_with_its_names_in_order() {
        let store = store_with_two_phones();
        let request = websites(&["b.com", "a.com", "c.net"], Some(2));
        let (rule, _) = created(store.create_rule(&request, ts(5_000), "Watching.").unwrap());
        assert_eq!(rule.subject, request.subject);
        assert_eq!(rule.timing, request.timing);
        assert_eq!(rule.mode, RuleMode::WatchOnly);
        assert_eq!(store.rule_counts().unwrap().programs, 0);
    }

    #[test]
    fn refuses_a_second_rule_for_a_program_and_a_rule_for_an_unknown_device() {
        let store = Store::open_in_memory().unwrap();
        created(store.create_rule(&program("chrome"), ts(1), "a").unwrap());
        assert_eq!(
            store.create_rule(&program("chrome"), ts(2), "b").unwrap(),
            CreateOutcome::ProgramHasRule
        );
        assert_eq!(
            store
                .create_rule(&websites(&["a.com"], Some(99)), ts(3), "c")
                .unwrap(),
            CreateOutcome::UnknownDevice
        );
        assert_eq!(
            store.list_changes().unwrap().len(),
            1,
            "nothing else was written"
        );
    }

    #[test]
    fn changes_only_what_the_patch_names_and_writes_nothing_when_nothing_differs() {
        let store = Store::open_in_memory().unwrap();
        let (rule, _) = created(store.create_rule(&program("chrome"), ts(1), "a").unwrap());
        let patch = UpdateRuleRequest {
            mode: Some(RuleMode::WatchOnly),
            ..UpdateRuleRequest::default()
        };
        let updated = store
            .update_rule(rule.id, &patch, ts(2), "watching")
            .unwrap()
            .unwrap();
        assert_eq!(updated.before.mode, RuleMode::Enforce);
        assert_eq!(updated.after.mode, RuleMode::WatchOnly);
        assert!(updated.after.enabled);
        assert!(updated.change_id.is_some());

        let again = store
            .update_rule(rule.id, &patch, ts(3), "watching")
            .unwrap()
            .unwrap();
        assert_eq!(again.change_id, None);
        assert_eq!(store.list_changes().unwrap().len(), 2);
        assert!(store.update_rule(99, &patch, ts(4), "x").unwrap().is_none());
    }

    #[test]
    fn undoes_a_new_rule_by_removing_it() {
        let store = Store::open_in_memory().unwrap();
        let (rule, change_id) = created(
            store
                .create_rule(&program("chrome"), ts(1), "Blocked chrome.")
                .unwrap(),
        );
        assert_eq!(
            store.undo_change(change_id, ts(2), &[]).unwrap(),
            UndoOutcome::Undone {
                text: "Blocked chrome.".to_owned()
            }
        );
        assert!(store.rule(rule.id).unwrap().is_none());
        let list = store.list_changes().unwrap();
        assert_eq!(list[0].text, "Undid: Blocked chrome.");
        assert!(!list[0].can_undo && !list[1].can_undo);
    }

    #[test]
    fn undoes_a_removed_rule_by_making_it_again_with_the_same_id_and_names() {
        let store = store_with_two_phones();
        let (rule, _) = created(
            store
                .create_rule(&websites(&["a.com", "b.com"], Some(2)), ts(1), "made")
                .unwrap(),
        );
        store
            .delete_rule(rule.id, ts(2), "Removed.")
            .unwrap()
            .unwrap();
        assert!(store.rule(rule.id).unwrap().is_none());
        let id = store.newest_undoable_change().unwrap().unwrap();
        assert!(matches!(
            store.undo_change(id, ts(3), &[]).unwrap(),
            UndoOutcome::Undone { .. }
        ));
        assert_eq!(store.rule(rule.id).unwrap(), Some(rule));
    }

    #[test]
    fn undoes_an_edit_by_putting_the_old_values_back() {
        let store = Store::open_in_memory().unwrap();
        let (rule, _) = created(
            store
                .create_rule(&program("chrome"), ts(1), "made")
                .unwrap(),
        );
        let patch = UpdateRuleRequest {
            enabled: Some(false),
            mode: Some(RuleMode::WatchOnly),
            timing: Some(RuleTiming::Until { until: ts(9_000) }),
        };
        let updated = store
            .update_rule(rule.id, &patch, ts(2), "edited")
            .unwrap()
            .unwrap();
        store
            .undo_change(updated.change_id.unwrap(), ts(3), &[])
            .unwrap();
        assert_eq!(store.rule(rule.id).unwrap(), Some(rule));
    }

    #[test]
    fn undoes_only_the_newest_change_that_can_be_undone() {
        let store = Store::open_in_memory().unwrap();
        let (_, first) = created(store.create_rule(&program("a"), ts(1), "first").unwrap());
        let (_, second) = created(store.create_rule(&program("b"), ts(2), "second").unwrap());
        store
            .record_change(ts(3), "Paused blocking for 1 hour.")
            .unwrap();
        assert_eq!(
            store.undo_change(first, ts(4), &[]).unwrap(),
            UndoOutcome::NotUndoable
        );
        assert_eq!(
            store.undo_change(99, ts(4), &[]).unwrap(),
            UndoOutcome::UnknownChange
        );
        let list = store.list_changes().unwrap();
        assert_eq!(list.iter().filter(|change| change.can_undo).count(), 1);
        assert!(
            list.iter()
                .find(|change| change.id == second)
                .unwrap()
                .can_undo
        );
        assert!(matches!(
            store.undo_change(second, ts(5), &[]).unwrap(),
            UndoOutcome::Undone { .. }
        ));
        // Now the first one is the newest that can be undone.
        assert_eq!(store.newest_undoable_change().unwrap(), Some(first));
    }

    #[test]
    fn gives_up_on_an_undo_that_no_longer_fits() {
        let store = Store::open_in_memory().unwrap();
        let (rule, _) = created(
            store
                .create_rule(&program("chrome"), ts(1), "made")
                .unwrap(),
        );
        store.delete_rule(rule.id, ts(2), "removed").unwrap();
        // The program gets a new rule, so the old one cannot come back.
        created(
            store
                .create_rule(&program("chrome"), ts(3), "again")
                .unwrap(),
        );
        let removal = store.list_changes().unwrap()[1].id;
        // The newest one that can be undone is "again": take that back first.
        assert_eq!(
            store.undo_change(removal, ts(4), &[]).unwrap(),
            UndoOutcome::NotUndoable
        );
        let newest = store.newest_undoable_change().unwrap().unwrap();
        store.undo_change(newest, ts(5), &[]).unwrap();
        // The removal can come back now that the program is free.
        let removal = store.newest_undoable_change().unwrap().unwrap();
        assert!(matches!(
            store.undo_change(removal, ts(6), &[]).unwrap(),
            UndoOutcome::Undone { .. }
        ));
    }

    #[test]
    fn marks_an_undo_as_gone_when_it_cannot_be_done() {
        let store = Store::open_in_memory().unwrap();
        let (rule, _) = created(
            store
                .create_rule(&program("chrome"), ts(1), "made")
                .unwrap(),
        );
        store.delete_rule(rule.id, ts(2), "removed").unwrap();
        // Another rule takes the program, made outside the list of changes.
        store
            .connection()
            .execute(
                "INSERT INTO rules (kind, program, action, mode, timing, created_ms) \
                 VALUES ('program', 'chrome', 'block', 'enforce', 'always', 0)",
                [],
            )
            .unwrap();
        let removal = store.newest_undoable_change().unwrap().unwrap();
        assert_eq!(
            store.undo_change(removal, ts(3), &[]).unwrap(),
            UndoOutcome::NotUndoable
        );
        // It is not offered again, and the one before it is the newest now.
        let list = store.list_changes().unwrap();
        assert!(
            list.iter()
                .find(|change| change.id == removal)
                .is_some_and(|c| !c.can_undo)
        );
    }

    #[test]
    fn keeps_the_last_fifty_changes() {
        let store = Store::open_in_memory().unwrap();
        for n in 0..60 {
            store.record_change(ts(n), &format!("change {n}")).unwrap();
        }
        let list = store.list_changes().unwrap();
        assert_eq!(list.len(), MAX_CHANGES);
        assert_eq!(list[0].text, "change 59");
        assert_eq!(list[MAX_CHANGES - 1].text, "change 10");
    }

    #[test]
    fn remembers_a_pause_across_a_restart() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.pause_state().unwrap(), None);
        let pause = PauseState {
            until: Some(ts(60_000)),
            reason: PauseReason::User,
        };
        store.set_pause(Some(pause)).unwrap();
        assert_eq!(store.pause_state().unwrap(), Some(pause));
        let until_resumed = PauseState {
            until: None,
            reason: PauseReason::Crashes,
        };
        store.set_pause(Some(until_resumed)).unwrap();
        assert_eq!(store.pause_state().unwrap(), Some(until_resumed));
        store.set_pause(None).unwrap();
        assert_eq!(store.pause_state().unwrap(), None);
    }

    #[test]
    fn notices_a_start_after_a_stop_without_warning() {
        let store = Store::open_in_memory().unwrap();
        assert!(
            store.begin_run(ts(1_000)).unwrap().is_empty(),
            "the first start"
        );
        store.end_run().unwrap();
        assert!(
            store.begin_run(ts(2_000)).unwrap().is_empty(),
            "after a clean stop"
        );
        // Not stopped: the next start finds the mark.
        assert_eq!(store.begin_run(ts(3_000)).unwrap(), vec![ts(3_000)]);
        assert_eq!(
            store.begin_run(ts(4_000)).unwrap(),
            vec![ts(3_000), ts(4_000)]
        );
        // A clean stop does not forget them, but a day later they are forgotten.
        store.end_run().unwrap();
        assert_eq!(store.begin_run(ts(5_000)).unwrap().len(), 2);
        store.end_run().unwrap();
        assert!(store.begin_run(ts(5_000 + DAY_MS)).unwrap().is_empty());
    }

    #[test]
    fn remembers_program_files_once_under_a_lower_case_name() {
        let store = Store::open_in_memory().unwrap();
        let pair = |name: &str, path: &str| (name.to_owned(), path.to_owned());
        store
            .add_program_paths(
                &[
                    pair("Chrome", r"C:\a\chrome.exe"),
                    pair("chrome", r"D:\b\chrome.exe"),
                ],
                ts(1),
            )
            .unwrap();
        store
            .add_program_paths(&[pair("chrome", r"C:\a\chrome.exe")], ts(2))
            .unwrap();
        assert_eq!(
            store.program_paths().unwrap(),
            vec![
                pair("chrome", r"C:\a\chrome.exe"),
                pair("chrome", r"D:\b\chrome.exe")
            ]
        );
    }

    #[test]
    fn moves_the_rules_of_a_device_that_is_merged_into_another() {
        let store = store_with_two_phones();
        let (rule, _) = created(
            store
                .create_rule(&websites(&["a.com"], Some(2)), ts(1), "made")
                .unwrap(),
        );
        let (other, _) = created(
            store
                .create_rule(&websites(&["b.com"], Some(1)), ts(2), "made")
                .unwrap(),
        );
        store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();
        let moved = store.rule(rule.id).unwrap().unwrap();
        assert!(matches!(
            moved.subject,
            RuleSubject::Websites {
                device_id: Some(1),
                ..
            }
        ));
        assert_eq!(
            store.rule(other.id).unwrap().unwrap().subject,
            other.subject
        );
    }

    #[test]
    fn rejects_a_row_that_breaks_the_rules_of_the_table() {
        let store = Store::open_in_memory().unwrap();
        let insert = |sql: &str| store.connection().execute(sql, []);
        // A program rule with no program.
        assert!(
            insert("INSERT INTO rules (kind, action, mode, timing, created_ms) VALUES ('program', 'block', 'enforce', 'always', 0)")
                .is_err()
        );
        // A weekly rule with no days.
        assert!(
            insert("INSERT INTO rules (kind, action, mode, timing, created_ms) VALUES ('websites', 'block', 'enforce', 'weekly', 0)")
                .is_err()
        );
        // An allow rule for a program.
        assert!(
            insert("INSERT INTO rules (kind, program, action, mode, timing, created_ms) VALUES ('program', 'x', 'allow', 'enforce', 'always', 0)")
                .is_err()
        );
    }

    #[test]
    fn adds_up_what_the_filter_did_and_skips_a_rule_that_is_gone() {
        let store = Store::open_in_memory().unwrap();
        let (rule, _) = created(
            store
                .create_rule(
                    &websites(&["ads.example"], None),
                    ts(5_000),
                    "Watching ads.",
                )
                .unwrap(),
        );
        assert_eq!((rule.blocked_lookups, rule.would_block_lookups), (0, 0));
        store
            .add_rule_hits(&[(rule.id, 3, 0), (rule.id, 2, 5), (rule.id + 100, 9, 9)])
            .unwrap();
        let saved = store.rule(rule.id).unwrap().unwrap();
        assert_eq!((saved.blocked_lookups, saved.would_block_lookups), (5, 5));
        store
            .add_rule_hits(&[(rule.id, u64::MAX, u64::MAX)])
            .unwrap();
        let saved = store.rule(rule.id).unwrap().unwrap();
        assert_eq!(saved.blocked_lookups, u64::try_from(i64::MAX).unwrap());
        assert!(store.add_rule_hits(&[]).is_ok());
    }
}
