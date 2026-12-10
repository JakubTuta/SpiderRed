//! History of network use and of who was online (ADR-022).

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use spiderred_core::api::{HistoryResolution, NamedUsage, NewSpeedTest, SpeedTestResult};
use spiderred_core::history::{
    Cutoffs, HistoryBatch, LookupRow, NameKind, PresenceRow, Scope, SensorRow, Totals, UsageRow,
};
use spiderred_core::model::DeviceId;
use spiderred_core::program_files::ProgramFileRow;
use spiderred_core::quality;
use spiderred_core::speed_test;

use crate::error::StoreError;
use crate::store::Store;

/// What one program moved over a stretch of time (the preview of a rule, ADR-030).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgramActivity {
    /// Bytes sent and received.
    pub bytes: u64,
    /// On how many days it moved any.
    pub days: u32,
}

/// How often websites were asked for over a stretch of time (the preview of a rule, ADR-030).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LookupActivity {
    /// The number of lookups.
    pub lookups: u64,
    /// On how many days there were any.
    pub days: u32,
}

/// A name that was asked for, and how often, over a stretch of time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedName {
    /// The name as it was asked for.
    pub name: String,
    /// How often it was asked for.
    pub lookups: u64,
    /// How often of that a rule or a block list answered with "no".
    pub blocked: u64,
}

/// A day in milliseconds. Trimming deletes this much of the oldest history at a time.
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Trimming stops after this many steps, so a database that cannot get small enough does not
/// keep the thread busy. 400 days is more than the longest history.
const MAX_TRIM_STEPS: u32 = 400;

/// Every table that holds history. They are pruned and trimmed together.
const HISTORY_TABLES: [&str; 6] = [
    "usage_history",
    "quality_history",
    "name_history",
    "presence_history",
    "lookup_history",
    "sensor_history",
];

/// The resolutions of history, finest first.
const RESOLUTIONS: [HistoryResolution; 3] = [
    HistoryResolution::Minute,
    HistoryResolution::Hour,
    HistoryResolution::Day,
];

/// Deletes the rows of one table and resolution that start before `?2`. `resolution` is the
/// first column of every primary key, so this is a range search and not a scan of the table.
fn delete_older_sql(table: &str) -> String {
    format!("DELETE FROM {table} WHERE resolution = ?1 AND bucket_ms < ?2")
}

/// The oldest bucket of one table and resolution, by the same key.
fn oldest_sql(table: &str) -> String {
    format!("SELECT MIN(bucket_ms) FROM {table} WHERE resolution = ?1")
}

/// The start of the oldest bucket in all history, or `None` when there is none.
fn oldest_bucket(connection: &Connection) -> Result<Option<i64>, rusqlite::Error> {
    let mut oldest: Option<i64> = None;
    for table in HISTORY_TABLES {
        let mut statement = connection.prepare_cached(&oldest_sql(table))?;
        for resolution in RESOLUTIONS {
            let found: Option<i64> =
                statement.query_row([resolution.as_str()], |row| row.get(0))?;
            oldest = match (oldest, found) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
    }
    Ok(oldest)
}

/// The most time one device can be online in a bucket. A day is allowed 25 hours, because a day
/// when the clocks go back is that long.
const CAP_ONLINE_MS: &str = "CASE resolution WHEN 'minute' THEN 60000 \
                             WHEN 'hour' THEN 3600000 ELSE 90000000 END";

impl Store {
    /// Adds a batch of history to what is saved, in one transaction. Presence of a device that
    /// was merged into another is saved under the other; presence of an unknown device is
    /// skipped.
    pub fn record_history(&self, batch: &HistoryBatch) -> Result<(), StoreError> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut connection = self.connection();
        let transaction = connection.transaction()?;

        for row in &batch.usage {
            transaction
                .prepare_cached(
                    "INSERT INTO usage_history \
                     (resolution, bucket_ms, scope, received_bytes, sent_bytes, measured_ms) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (resolution, bucket_ms, scope) DO UPDATE SET \
                     received_bytes = received_bytes + excluded.received_bytes, \
                     sent_bytes = sent_bytes + excluded.sent_bytes, \
                     measured_ms = measured_ms + excluded.measured_ms",
                )?
                .execute(params![
                    row.resolution.as_str(),
                    row.bucket_ms,
                    row.scope.as_str(),
                    to_i64(row.totals.received),
                    to_i64(row.totals.sent),
                    to_i64(row.totals.measured_ms),
                ])?;
        }

        let mut name_ids: HashMap<(NameKind, &str), i64> = HashMap::new();
        for row in &batch.names {
            let key = (row.kind, row.name.as_str());
            let name_id = if let Some(id) = name_ids.get(&key) {
                *id
            } else {
                let id: i64 = transaction
                    .prepare_cached(
                        "INSERT INTO history_names (kind, name) VALUES (?1, ?2) \
                         ON CONFLICT (kind, name) DO UPDATE SET name = excluded.name \
                         RETURNING id",
                    )?
                    .query_row(params![row.kind.as_str(), row.name], |r| r.get(0))?;
                name_ids.insert(key, id);
                id
            };
            transaction
                .prepare_cached(
                    "INSERT INTO name_history \
                     (resolution, bucket_ms, name_id, received_bytes, sent_bytes) \
                     VALUES (?1, ?2, ?3, ?4, ?5) \
                     ON CONFLICT (resolution, bucket_ms, name_id) DO UPDATE SET \
                     received_bytes = received_bytes + excluded.received_bytes, \
                     sent_bytes = sent_bytes + excluded.sent_bytes",
                )?
                .execute(params![
                    row.resolution.as_str(),
                    row.bucket_ms,
                    name_id,
                    to_i64(row.received),
                    to_i64(row.sent),
                ])?;
        }

        save_program_files(&transaction, &batch.program_files)?;

        let mut devices: HashMap<DeviceId, Option<i64>> = HashMap::new();
        let upsert_presence = format!(
            "INSERT INTO presence_history (resolution, bucket_ms, device_id, online_ms) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (resolution, bucket_ms, device_id) DO UPDATE SET \
             online_ms = MIN(online_ms + excluded.online_ms, {CAP_ONLINE_MS})"
        );
        for row in &batch.presence {
            let Some(device) = resolve_device(&transaction, &mut devices, row.device_id)? else {
                continue;
            };
            transaction
                .prepare_cached(&upsert_presence)?
                .execute(params![
                    row.resolution.as_str(),
                    row.bucket_ms,
                    device,
                    to_i64(row.online_ms),
                ])?;
        }

        save_lookups(&transaction, &batch.lookups, &mut name_ids, &mut devices)?;
        save_sensor(&transaction, &batch.sensor)?;
        transaction.commit()?;
        Ok(())
    }

    /// How long the DNS sensor listened, and how many lookups it saw, per bucket from `from_ms`
    /// to `to_ms`.
    pub fn sensor_rows(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<SensorRow>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT bucket_ms, measured_ms, lookups, blocked FROM sensor_history \
             WHERE resolution = ?1 AND bucket_ms BETWEEN ?2 AND ?3 ORDER BY bucket_ms",
        )?;
        let rows = statement.query_map(params![resolution.as_str(), from_ms, to_ms], |row| {
            Ok(SensorRow {
                resolution,
                bucket_ms: row.get(0)?,
                measured_ms: to_u64(row.get(1)?),
                lookups: to_u64(row.get(2)?),
                blocked: to_u64(row.get(3)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// How many lookups each device made from `from_ms` to `to_ms`, most first.
    pub fn lookups_by_device(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<(DeviceId, u64)>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT device_id, SUM(lookups) FROM lookup_history \
             WHERE resolution = ?1 AND bucket_ms BETWEEN ?2 AND ?3 \
             GROUP BY device_id ORDER BY SUM(lookups) DESC, device_id",
        )?;
        let rows = statement.query_map(params![resolution.as_str(), from_ms, to_ms], |row| {
            Ok((DeviceId(row.get(0)?), to_u64(row.get(1)?)))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The names a device asked for most from `from_ms` to `to_ms`, most asked first, with how
    /// often. At most `limit` names.
    pub fn lookups_of_device(
        &self,
        device: DeviceId,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<Vec<AskedName>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT n.name, SUM(h.lookups), SUM(h.blocked) \
             FROM lookup_history h JOIN history_names n ON n.id = h.name_id \
             WHERE h.device_id = ?1 AND h.resolution = ?2 AND h.bucket_ms BETWEEN ?3 AND ?4 \
             GROUP BY h.name_id ORDER BY SUM(h.lookups) DESC, n.name LIMIT ?5",
        )?;
        let rows = statement.query_map(
            params![
                device.0,
                resolution.as_str(),
                from_ms,
                to_ms,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(AskedName {
                    name: row.get(0)?,
                    lookups: to_u64(row.get(1)?),
                    blocked: to_u64(row.get(2)?),
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The names that were blocked most from `from_ms` to `to_ms`, most blocked first, with how
    /// often they were asked for and how often of that blocked. At most `limit` names. No
    /// device is part of the answer.
    pub fn blocked_names(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<Vec<AskedName>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT n.name, SUM(h.lookups), SUM(h.blocked) \
             FROM lookup_history h JOIN history_names n ON n.id = h.name_id \
             WHERE h.resolution = ?1 AND h.bucket_ms BETWEEN ?2 AND ?3 AND h.blocked > 0 \
             GROUP BY h.name_id ORDER BY SUM(h.blocked) DESC, n.name LIMIT ?4",
        )?;
        let rows = statement.query_map(
            params![
                resolution.as_str(),
                from_ms,
                to_ms,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(AskedName {
                    name: row.get(0)?,
                    lookups: to_u64(row.get(1)?),
                    blocked: to_u64(row.get(2)?),
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every pair of device and name that was asked for since `from_ms`, once each. For the
    /// coverage check, which only wants to know who asked and for which services.
    pub fn lookup_pairs_since(&self, from_ms: i64) -> Result<Vec<(DeviceId, String)>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT DISTINCT h.device_id, n.name \
             FROM lookup_history h JOIN history_names n ON n.id = h.name_id \
             WHERE h.resolution = 'hour' AND h.bucket_ms >= ?1",
        )?;
        let rows = statement.query_map([from_ms], |row| {
            Ok((DeviceId(row.get(0)?), row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Adds echo request counts to what is saved, in one transaction.
    pub fn record_quality(&self, rows: &[quality::Row]) -> Result<(), StoreError> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        for row in rows {
            transaction
                .prepare_cached(
                    "INSERT INTO quality_history \
                     (resolution, bucket_ms, target, requests, lost, time_sum_us, slowest_us) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                     ON CONFLICT (resolution, bucket_ms, target) DO UPDATE SET \
                     requests = requests + excluded.requests, \
                     lost = lost + excluded.lost, \
                     time_sum_us = time_sum_us + excluded.time_sum_us, \
                     slowest_us = MAX(slowest_us, excluded.slowest_us)",
                )?
                .execute(params![
                    row.resolution.as_str(),
                    row.bucket_ms,
                    row.target.as_str(),
                    to_i64(row.totals.requests),
                    to_i64(row.totals.lost),
                    to_i64(row.totals.time_sum_us),
                    to_i64(row.totals.slowest_us),
                ])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// The echo request counts of every bucket from `from_ms` to `to_ms`, both included.
    pub fn quality_rows(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<quality::Row>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT bucket_ms, target, requests, lost, time_sum_us, slowest_us \
             FROM quality_history WHERE resolution = ?1 AND bucket_ms BETWEEN ?2 AND ?3 \
             ORDER BY bucket_ms, target",
        )?;
        let rows = statement.query_map(params![resolution.as_str(), from_ms, to_ms], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                [
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ],
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (bucket_ms, target, [requests, lost, time_sum_us, slowest_us]) = row?;
            let target = quality::Target::parse(&target)
                .ok_or_else(|| StoreError::Corrupt(format!("bad quality target {target:?}")))?;
            found.push(quality::Row {
                resolution,
                bucket_ms,
                target,
                totals: quality::Totals {
                    requests: to_u64(requests),
                    lost: to_u64(lost),
                    time_sum_us: to_u64(time_sum_us),
                    slowest_us: to_u64(slowest_us),
                },
            });
        }
        Ok(found)
    }

    /// Saves the result of a speed test that ended at `at_ms`, and forgets the oldest ones beyond
    /// [`speed_test::KEPT`].
    pub fn record_speed_test(&self, at_ms: i64, test: &NewSpeedTest) -> Result<(), StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT OR REPLACE INTO speed_tests \
             (at_ms, download_mbps, upload_mbps, latency_ms, server) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                at_ms,
                test.download_mbps,
                test.upload_mbps,
                test.latency_ms,
                test.server
            ],
        )?;
        transaction.execute(
            "DELETE FROM speed_tests WHERE at_ms NOT IN \
             (SELECT at_ms FROM speed_tests ORDER BY at_ms DESC LIMIT ?1)",
            [speed_test::KEPT],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// The newest speed tests, newest first, at most `limit`.
    pub fn speed_tests(&self, limit: u32) -> Result<Vec<SpeedTestResult>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT at_ms, download_mbps, upload_mbps, latency_ms, server \
             FROM speed_tests ORDER BY at_ms DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                NewSpeedTest {
                    download_mbps: row.get(1)?,
                    upload_mbps: row.get(2)?,
                    latency_ms: row.get(3)?,
                    server: row.get(4)?,
                },
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (at_ms, test) = row?;
            let at = jiff::Timestamp::from_millisecond(at_ms)
                .map_err(|_| StoreError::Corrupt(format!("bad speed test time {at_ms}")))?;
            found.push(speed_test::result(at, test));
        }
        Ok(found)
    }

    /// The numbers per scope of every bucket from `from_ms` to `to_ms`, both included.
    pub fn usage_rows(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<UsageRow>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT bucket_ms, scope, received_bytes, sent_bytes, measured_ms \
             FROM usage_history WHERE resolution = ?1 AND bucket_ms BETWEEN ?2 AND ?3 \
             ORDER BY bucket_ms, scope",
        )?;
        let rows = statement.query_map(params![resolution.as_str(), from_ms, to_ms], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let mut usage = Vec::new();
        for row in rows {
            let (bucket_ms, scope, received, sent, measured) = row?;
            let scope = Scope::parse(&scope)
                .ok_or_else(|| StoreError::Corrupt(format!("bad history scope {scope:?}")))?;
            usage.push(UsageRow {
                resolution,
                bucket_ms,
                scope,
                totals: Totals {
                    received: to_u64(received),
                    sent: to_u64(sent),
                    measured_ms: to_u64(measured),
                },
            });
        }
        Ok(usage)
    }

    /// What the program `program` moved from `from_ms` to `to_ms`, read from the day buckets,
    /// and on how many days that was. The name is compared without regard to case.
    pub fn program_activity(
        &self,
        program: &str,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<ProgramActivity, StoreError> {
        let connection = self.read();
        let (bytes, days): (i64, i64) = connection.query_row(
            "SELECT COALESCE(SUM(h.received_bytes + h.sent_bytes), 0), COUNT(DISTINCT h.bucket_ms) FROM name_history h JOIN history_names n ON n.id = h.name_id WHERE h.resolution = 'day' AND n.kind = 'program' AND lower(n.name) = lower(?1) AND h.bucket_ms BETWEEN ?2 AND ?3 AND h.received_bytes + h.sent_bytes > 0",
            params![program, from_ms, to_ms],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(ProgramActivity {
            bytes: to_u64(bytes),
            days: u32::try_from(days).unwrap_or(u32::MAX),
        })
    }

    /// How often devices asked for the websites `names` (each name covers the names below it)
    /// from `from_ms` to `to_ms`, read from the day buckets, and on how many days that was.
    /// `device` limits it to one device.
    pub fn lookup_activity(
        &self,
        names: &[String],
        device: Option<DeviceId>,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<LookupActivity, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT h.bucket_ms, h.device_id, SUM(h.lookups) FROM lookup_history h JOIN history_names n ON n.id = h.name_id WHERE h.resolution = 'day' AND h.bucket_ms BETWEEN ?1 AND ?2 AND (?3 IS NULL OR h.device_id = ?3) AND (n.name = ?4 OR substr(n.name, -(length(?4) + 1)) = '.' || ?4) GROUP BY h.bucket_ms, h.device_id",
        )?;
        let mut lookups: u64 = 0;
        let mut days = std::collections::BTreeSet::new();
        // A name that sits below two of the names is counted for each, so the names of one rule
        // must not overlap. A rule is cleaned up that way before it is saved.
        for name in names {
            let rows = statement.query_map(
                params![from_ms, to_ms, device.map(|device| device.0), name],
                |row| Ok((row.get::<_, i64>(0)?, to_u64(row.get(2)?))),
            )?;
            for row in rows {
                let (bucket, count) = row?;
                lookups = lookups.saturating_add(count);
                days.insert(bucket);
            }
        }
        Ok(LookupActivity {
            lookups,
            days: u32::try_from(days.len()).unwrap_or(u32::MAX),
        })
    }

    /// How often one device asked for any website from `from_ms` to `to_ms`, read from the day
    /// buckets, and on how many days that was. What a rule that blocks the whole device would
    /// have touched.
    pub fn device_lookup_activity(
        &self,
        device: DeviceId,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<LookupActivity, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT bucket_ms, SUM(lookups) FROM lookup_history WHERE resolution = 'day' AND device_id = ?1 AND bucket_ms BETWEEN ?2 AND ?3 GROUP BY bucket_ms",
        )?;
        let rows = statement.query_map(params![device.0, from_ms, to_ms], |row| {
            Ok(to_u64(row.get(1)?))
        })?;
        let mut lookups: u64 = 0;
        let mut days: u32 = 0;
        for count in rows {
            lookups = lookups.saturating_add(count?);
            days = days.saturating_add(1);
        }
        Ok(LookupActivity { lookups, days })
    }

    /// The `limit` programs or websites that used the most data from `from_ms` to `to_ms`,
    /// busiest first.
    pub fn top_names(
        &self,
        kind: NameKind,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<Vec<NamedUsage>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT n.name, SUM(h.received_bytes), SUM(h.sent_bytes) \
             FROM name_history h JOIN history_names n ON n.id = h.name_id \
             WHERE h.resolution = ?1 AND n.kind = ?2 AND h.bucket_ms BETWEEN ?3 AND ?4 \
             GROUP BY h.name_id \
             ORDER BY SUM(h.received_bytes) + SUM(h.sent_bytes) DESC, n.name \
             LIMIT ?5",
        )?;
        let rows = statement.query_map(
            params![
                resolution.as_str(),
                kind.as_str(),
                from_ms,
                to_ms,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(NamedUsage {
                    name: row.get(0)?,
                    received_bytes: to_u64(row.get(1)?),
                    sent_bytes: to_u64(row.get(2)?),
                    about: None,
                    includes: Vec::new(),
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// How long each device was online, per bucket, from `from_ms` to `to_ms`.
    pub fn presence_rows(
        &self,
        resolution: HistoryResolution,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<PresenceRow>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT bucket_ms, device_id, online_ms FROM presence_history \
             WHERE resolution = ?1 AND bucket_ms BETWEEN ?2 AND ?3 \
             ORDER BY bucket_ms, device_id",
        )?;
        let rows = statement.query_map(params![resolution.as_str(), from_ms, to_ms], |row| {
            Ok(PresenceRow {
                resolution,
                bucket_ms: row.get(0)?,
                device_id: DeviceId(row.get(1)?),
                online_ms: to_u64(row.get(2)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// What the files of programs say about themselves, for the programs in the history.
    pub fn program_files(&self) -> Result<Vec<ProgramFileRow>, StoreError> {
        let connection = self.read();
        let mut statement = connection.prepare_cached(
            "SELECT program, description, company, mixed FROM program_files ORDER BY program",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ProgramFileRow {
                program: row.get(0)?,
                description: row.get(1)?,
                company: row.get(2)?,
                mixed: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Deletes the rows that are older than the cutoffs. Returns how many rows went.
    pub fn prune_history(&self, cutoffs: &Cutoffs) -> Result<usize, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let mut deleted = 0;
        for (resolution, before_ms) in [
            (HistoryResolution::Minute, cutoffs.minute_before_ms),
            (HistoryResolution::Hour, cutoffs.hour_before_ms),
            (HistoryResolution::Day, cutoffs.day_before_ms),
        ] {
            for table in HISTORY_TABLES {
                deleted += transaction.execute(
                    &delete_older_sql(table),
                    params![resolution.as_str(), before_ms],
                )?;
            }
        }
        deleted += transaction.execute(
            "DELETE FROM speed_tests WHERE at_ms < ?1",
            [cutoffs.day_before_ms],
        )?;
        forget_unused_names(&transaction)?;
        transaction.commit()?;
        Ok(deleted)
    }

    /// While the database holds more than `max_bytes`, deletes the oldest day of history. Stops
    /// when it is small enough or when there is no history left. Devices are never touched.
    /// The store is free for other calls between two days.
    pub fn trim_history(&self, max_bytes: u64) -> Result<(), StoreError> {
        for _ in 0..MAX_TRIM_STEPS {
            let mut connection = self.connection();
            if used_bytes(&connection)? <= max_bytes {
                return Ok(());
            }
            let Some(oldest) = oldest_bucket(&connection)? else {
                return Ok(());
            };
            let before_ms = oldest.saturating_add(DAY_MS);
            let transaction = connection.transaction()?;
            for table in HISTORY_TABLES {
                for resolution in RESOLUTIONS {
                    transaction.execute(
                        &delete_older_sql(table),
                        params![resolution.as_str(), before_ms],
                    )?;
                }
            }
            forget_unused_names(&transaction)?;
            transaction.commit()?;
        }
        Ok(())
    }

    /// Deletes all history and gives the space back. Devices and settings stay.
    pub fn delete_history(&self) -> Result<(), StoreError> {
        let connection = self.connection();
        connection.execute_batch(
            "BEGIN; \
             DELETE FROM usage_history; \
             DELETE FROM name_history; \
             DELETE FROM presence_history; \
             DELETE FROM lookup_history; \
             DELETE FROM sensor_history; \
             DELETE FROM quality_history; \
             DELETE FROM speed_tests; \
             DELETE FROM history_names; \
             DELETE FROM program_files; \
             COMMIT;",
        )?;
        connection.execute_batch("VACUUM")?;
        Ok(())
    }

    /// How much of the database file is in use, in bytes. Pages that were freed by deleting are
    /// not counted: SQLite reuses them before it makes the file bigger.
    pub fn used_bytes(&self) -> Result<u64, StoreError> {
        used_bytes(&self.read())
    }
}

/// Moves a merged device's presence to the device that stays.
/// Called inside the merge transaction.
pub(crate) fn move_presence(
    connection: &Connection,
    keep: DeviceId,
    other: DeviceId,
) -> Result<(), rusqlite::Error> {
    connection.execute(
        &format!(
            "INSERT INTO presence_history (resolution, bucket_ms, device_id, online_ms) \
             SELECT resolution, bucket_ms, ?1, online_ms FROM presence_history \
             WHERE device_id = ?2 \
             ON CONFLICT (resolution, bucket_ms, device_id) DO UPDATE SET \
             online_ms = MIN(online_ms + excluded.online_ms, {CAP_ONLINE_MS})"
        ),
        params![keep.0, other.0],
    )?;
    connection.execute(
        "DELETE FROM presence_history WHERE device_id = ?1",
        [other.0],
    )?;
    Ok(())
}

/// Adds lookups per device and name. A device that was merged into another is saved under the
/// other; a device that is not known is skipped.
fn save_lookups<'a>(
    connection: &Connection,
    rows: &'a [LookupRow],
    name_ids: &mut HashMap<(NameKind, &'a str), i64>,
    devices: &mut HashMap<DeviceId, Option<i64>>,
) -> Result<(), rusqlite::Error> {
    for row in rows {
        let Some(device) = resolve_device(connection, devices, row.device_id)? else {
            continue;
        };
        let key = (NameKind::Website, row.name.as_str());
        let name_id = if let Some(id) = name_ids.get(&key) {
            *id
        } else {
            let id: i64 = connection
                .prepare_cached(
                    "INSERT INTO history_names (kind, name) VALUES (?1, ?2) \
                     ON CONFLICT (kind, name) DO UPDATE SET name = excluded.name \
                     RETURNING id",
                )?
                .query_row(params![key.0.as_str(), row.name], |r| r.get(0))?;
            name_ids.insert(key, id);
            id
        };
        connection
            .prepare_cached(
                "INSERT INTO lookup_history \
                 (resolution, bucket_ms, device_id, name_id, lookups, blocked) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                 ON CONFLICT (resolution, bucket_ms, device_id, name_id) DO UPDATE SET \
                 lookups = lookups + excluded.lookups, blocked = blocked + excluded.blocked",
            )?
            .execute(params![
                row.resolution.as_str(),
                row.bucket_ms,
                device,
                name_id,
                to_i64(row.lookups),
                to_i64(row.blocked),
            ])?;
    }

    Ok(())
}

/// Adds how long the DNS sensor listened and how many lookups it saw.
fn save_sensor(connection: &Connection, rows: &[SensorRow]) -> Result<(), rusqlite::Error> {
    let upsert_sensor = format!(
        "INSERT INTO sensor_history (resolution, bucket_ms, measured_ms, lookups, blocked) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT (resolution, bucket_ms) DO UPDATE SET \
         measured_ms = MIN(measured_ms + excluded.measured_ms, {CAP_ONLINE_MS}), \
         lookups = lookups + excluded.lookups, blocked = blocked + excluded.blocked"
    );
    for row in rows {
        connection.prepare_cached(&upsert_sensor)?.execute(params![
            row.resolution.as_str(),
            row.bucket_ms,
            to_i64(row.measured_ms),
            to_i64(row.lookups),
            to_i64(row.blocked),
        ])?;
    }
    Ok(())
}

/// Moves a merged device's lookups to the device that stays.
/// Called inside the merge transaction.
pub(crate) fn move_lookups(
    connection: &Connection,
    keep: DeviceId,
    other: DeviceId,
) -> Result<(), rusqlite::Error> {
    connection.execute(
        "INSERT INTO lookup_history (resolution, bucket_ms, device_id, name_id, lookups, blocked) \
         SELECT resolution, bucket_ms, ?1, name_id, lookups, blocked FROM lookup_history \
         WHERE device_id = ?2 \
         ON CONFLICT (resolution, bucket_ms, device_id, name_id) DO UPDATE SET \
         lookups = lookups + excluded.lookups, blocked = blocked + excluded.blocked",
        params![keep.0, other.0],
    )?;
    connection.execute("DELETE FROM lookup_history WHERE device_id = ?1", [other.0])?;
    Ok(())
}

/// The device a row of history is saved under: the one a merged device was merged into. `None`
/// for a device that is not known. Answers are remembered in `known`.
fn resolve_device(
    connection: &Connection,
    known: &mut HashMap<DeviceId, Option<i64>>,
    device: DeviceId,
) -> Result<Option<i64>, rusqlite::Error> {
    if let Some(found) = known.get(&device) {
        return Ok(*found);
    }
    let found: Option<i64> = connection
        .prepare_cached("SELECT COALESCE(merged_into, id) FROM devices WHERE id = ?1")?
        .query_row([device.0], |r| r.get(0))
        .optional()?;
    known.insert(device, found);
    Ok(found)
}

/// Saves what program files say about themselves. A newer row replaces an older one.
fn save_program_files(
    connection: &Connection,
    rows: &[ProgramFileRow],
) -> Result<(), rusqlite::Error> {
    for row in rows {
        connection
            .prepare_cached(
                "INSERT INTO program_files (program, description, company, mixed) \
                 VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (program) DO UPDATE SET \
                 description = excluded.description, company = excluded.company, \
                 mixed = excluded.mixed",
            )?
            .execute(params![
                row.program,
                row.description,
                row.company,
                row.mixed
            ])?;
    }
    Ok(())
}

fn forget_unused_names(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.execute(
        "DELETE FROM history_names WHERE id NOT IN (SELECT name_id FROM name_history) \
         AND id NOT IN (SELECT name_id FROM lookup_history)",
        [],
    )?;
    // What a file said about a program is only kept while the program is in the history.
    connection.execute(
        "DELETE FROM program_files WHERE program NOT IN \
         (SELECT name FROM history_names WHERE kind = 'program')",
        [],
    )?;
    Ok(())
}

fn used_bytes(connection: &Connection) -> Result<u64, StoreError> {
    let read = |pragma: &str| -> Result<i64, rusqlite::Error> {
        connection.pragma_query_value(None, pragma, |row| row.get(0))
    };
    let pages = read("page_count")?.saturating_sub(read("freelist_count")?);
    Ok(to_u64(pages).saturating_mul(to_u64(read("page_size")?)))
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn to_u64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use jiff::tz::TimeZone;
    use spiderred_core::devices::Sighting;
    use spiderred_core::history::{DeviceLookup, HistoryBuffer, PcUse, cutoffs};
    use spiderred_core::model::MacAddress;
    use std::time::Duration;

    use super::*;

    /// What SQLite says it does for `sql`, one line per step.
    fn plan(connection: &Connection, sql: &str) -> String {
        let mut statement = connection
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let values: Vec<rusqlite::types::Value> = (0..statement.parameter_count())
            .map(|n| {
                if n == 0 {
                    "minute".to_owned().into()
                } else {
                    0_i64.into()
                }
            })
            .collect();
        let rows = statement
            .query_map(rusqlite::params_from_iter(values), |row| {
                row.get::<_, String>(3)
            })
            .unwrap();
        rows.map(Result::unwrap).collect::<Vec<_>>().join("; ")
    }

    #[test]
    fn prunes_and_trims_by_the_primary_key_and_never_scans_a_history_table() {
        let store = Store::open_in_memory().unwrap();
        let connection = store.connection();
        for table in HISTORY_TABLES {
            for sql in [oldest_sql(table), delete_older_sql(table)] {
                let plan = plan(&connection, &sql);
                assert!(
                    plan.contains("SEARCH") && !plan.contains("SCAN"),
                    "{sql} runs as: {plan}"
                );
            }
        }
    }

    const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);
    const PHONE_B: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn store_with_two_phones() -> Store {
        let store = Store::open_in_memory().unwrap();
        for (mac, ip) in [(PHONE, "192.168.1.20"), (PHONE_B, "192.168.1.21")] {
            store
                .record_sightings(
                    &[Sighting {
                        mac,
                        ips: vec![ip.parse().unwrap()],
                        confirmed: true,
                        is_this_pc: false,
                    }],
                    at("2026-12-01T00:00:00Z"),
                )
                .unwrap();
        }
        store
    }

    fn pc_use<'a>(program: &'a str, website: Option<&'a str>, received: u64) -> PcUse<'a> {
        PcUse {
            program,
            website,
            internet: true,
            received,
            sent: received / 10,
        }
    }

    fn batch_of(minute: &str, uses: &[PcUse<'_>], online: &[DeviceId]) -> HistoryBatch {
        let mut buffer = HistoryBuffer::new();
        let when = at(minute);
        buffer.add_watch(when, Duration::from_secs(10));
        buffer.add_pc(when, Duration::from_secs(10), uses);
        buffer.add_presence(when, Duration::from_secs(10), online);
        buffer.drain(&TimeZone::UTC)
    }

    fn day_start() -> i64 {
        at("2026-12-02T00:00:00Z").as_millisecond()
    }

    #[test]
    fn saves_nothing_of_a_batch_when_a_later_part_of_it_cannot_be_written() {
        let store = store_with_two_phones();
        // The last thing a batch writes is the time devices were online.
        store
            .connection()
            .execute_batch("DROP TABLE presence_history")
            .unwrap();

        let saved = store.record_history(&batch_of(
            "2026-12-02T10:05:10Z",
            &[pc_use("chrome", Some("example.com"), 1_000)],
            &[DeviceId(1)],
        ));

        assert!(saved.is_err());
        assert!(
            store
                .usage_rows(HistoryResolution::Minute, 0, i64::MAX)
                .unwrap()
                .is_empty(),
            "the numbers written before the failure are taken back"
        );
        assert!(
            store
                .top_names(NameKind::Program, HistoryResolution::Day, 0, i64::MAX, 10)
                .unwrap()
                .is_empty(),
            "so are the names"
        );
    }

    #[test]
    fn adds_new_numbers_to_the_ones_already_saved_at_every_resolution() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[pc_use("chrome", Some("example.com"), 1_000)],
                &[DeviceId(1)],
            ))
            .unwrap();
        store
            .record_history(&batch_of(
                "2026-12-02T10:40:10Z",
                &[pc_use("chrome", Some("example.com"), 500)],
                &[DeviceId(1)],
            ))
            .unwrap();

        let day = store
            .usage_rows(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        let pc = day.iter().find(|row| row.scope == Scope::Pc).unwrap();
        assert_eq!(pc.totals.received, 1_500);
        assert_eq!(pc.totals.measured_ms, 20_000);

        let hour = store
            .usage_rows(
                HistoryResolution::Hour,
                at("2026-12-02T10:00:00Z").as_millisecond(),
                at("2026-12-02T10:00:00Z").as_millisecond(),
            )
            .unwrap();
        assert_eq!(
            hour.iter()
                .find(|r| r.scope == Scope::Pc)
                .unwrap()
                .totals
                .received,
            1_500
        );

        let minutes = store
            .usage_rows(
                HistoryResolution::Minute,
                at("2026-12-02T10:00:00Z").as_millisecond(),
                at("2026-12-02T10:59:00Z").as_millisecond(),
            )
            .unwrap();
        let received: Vec<u64> = minutes
            .iter()
            .filter(|row| row.scope == Scope::Pc)
            .map(|row| row.totals.received)
            .collect();
        assert_eq!(received, [1_000, 500]);
    }

    #[test]
    fn lists_the_busiest_programs_and_websites_separately() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[
                    pc_use("chrome", Some("www.youtube.com"), 9_000),
                    pc_use("steam", Some("store.example.com"), 3_000),
                    pc_use("backup", None, 1_000),
                ],
                &[],
            ))
            .unwrap();
        let from = day_start();
        let to = from;
        let programs = store
            .top_names(NameKind::Program, HistoryResolution::Day, from, to, 2)
            .unwrap();
        let names: Vec<&str> = programs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["chrome", "steam"], "limited to the two busiest");
        assert_eq!(programs[0].received_bytes, 9_000);
        assert_eq!(programs[0].sent_bytes, 900);

        let websites = store
            .top_names(NameKind::Website, HistoryResolution::Day, from, to, 10)
            .unwrap();
        let names: Vec<&str> = websites.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["www.youtube.com", "store.example.com"]);
    }

    #[test]
    fn a_name_can_be_a_program_and_a_website() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[pc_use("example", Some("example"), 100)],
                &[],
            ))
            .unwrap();
        let count = |kind| {
            store
                .top_names(kind, HistoryResolution::Day, day_start(), day_start(), 10)
                .unwrap()
                .len()
        };
        assert_eq!((count(NameKind::Program), count(NameKind::Website)), (1, 1));
    }

    #[test]
    fn saves_presence_under_the_device_it_was_merged_into_and_skips_unknown_devices() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[],
                &[DeviceId(1), DeviceId(2), DeviceId(99)],
            ))
            .unwrap();
        store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();
        // A later sighting of the merged entry's id lands on the device that stayed.
        store
            .record_history(&batch_of("2026-12-02T10:06:10Z", &[], &[DeviceId(2)]))
            .unwrap();

        let rows = store
            .presence_rows(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        assert_eq!(rows.len(), 1, "one device left: {rows:?}");
        assert_eq!(rows[0].device_id, DeviceId(1));
        assert_eq!(
            rows[0].online_ms, 30_000,
            "10 s + 10 s moved by the merge + 10 s later"
        );
    }

    #[test]
    fn online_time_never_goes_over_the_length_of_the_bucket() {
        let store = store_with_two_phones();
        // Two entries of one phone were both online for the whole minute, then merged.
        let mut buffer = HistoryBuffer::new();
        buffer.add_presence(
            at("2026-12-02T10:05:10Z"),
            Duration::from_secs(50),
            &[DeviceId(1), DeviceId(2)],
        );
        store.record_history(&buffer.drain(&TimeZone::UTC)).unwrap();
        store.merge_devices(DeviceId(1), DeviceId(2), true).unwrap();
        let minute = at("2026-12-02T10:05:00Z").as_millisecond();
        let rows = store
            .presence_rows(HistoryResolution::Minute, minute, minute)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].online_ms, 60_000,
            "50 s + 50 s is capped at the minute"
        );
    }

    #[test]
    fn prunes_each_resolution_by_its_own_cutoff_and_forgets_unused_names() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-10-01T10:05:10Z",
                &[pc_use("old-program", Some("old.example.com"), 100)],
                &[DeviceId(1)],
            ))
            .unwrap();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[pc_use("new-program", None, 100)],
                &[DeviceId(1)],
            ))
            .unwrap();

        // Keep one week: minute rows two days, hour rows one week, day rows one week.
        let deleted = store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 7, &TimeZone::UTC))
            .unwrap();
        assert!(deleted > 0);

        let october = at("2026-10-01T00:00:00Z").as_millisecond();
        for resolution in [
            HistoryResolution::Minute,
            HistoryResolution::Hour,
            HistoryResolution::Day,
        ] {
            let old = store
                .usage_rows(resolution, october, october + 86_400_000 - 1)
                .unwrap();
            assert!(old.is_empty(), "{resolution:?} rows of October are gone");
        }
        let programs = store
            .top_names(NameKind::Program, HistoryResolution::Day, 0, i64::MAX, 10)
            .unwrap();
        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].name, "new-program");
        let websites = store
            .top_names(NameKind::Website, HistoryResolution::Day, 0, i64::MAX, 10)
            .unwrap();
        assert!(websites.is_empty());
        let names: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM history_names", [], |row| row.get(0))
            .unwrap();
        assert_eq!(names, 1, "names nobody uses any more are forgotten");
    }

    #[test]
    fn pruning_keeps_hours_for_a_month_even_when_days_are_kept_for_a_year() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-10-15T10:05:10Z",
                &[pc_use("a", None, 10)],
                &[],
            ))
            .unwrap();
        store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 365, &TimeZone::UTC))
            .unwrap();
        let day = at("2026-10-15T00:00:00Z").as_millisecond();
        let hour = at("2026-10-15T10:00:00Z").as_millisecond();
        assert!(
            !store
                .usage_rows(HistoryResolution::Day, day, day)
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .usage_rows(HistoryResolution::Hour, hour, hour)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn trims_the_oldest_history_first_and_leaves_devices_alone() {
        let store = store_with_two_phones();
        // 40 days of day rows with many names, so the file grows.
        let base = at("2026-10-20T00:00:00Z").as_millisecond();
        for day in 0..40_i64 {
            let mut buffer = HistoryBuffer::new();
            let names: Vec<String> = (0..60).map(|n| format!("program-{day}-{n}")).collect();
            let uses: Vec<PcUse<'_>> = names.iter().map(|n| pc_use(n, None, 1_000)).collect();
            let when = Timestamp::from_millisecond(base + day * 86_400_000 + 3_600_000).unwrap();
            buffer.add_pc(when, Duration::from_secs(5), &uses);
            store.record_history(&buffer.drain(&TimeZone::UTC)).unwrap();
        }
        let full = store.used_bytes().unwrap();
        let cap = full - full / 4;
        store.trim_history(cap).unwrap();

        assert!(store.used_bytes().unwrap() <= cap);
        let last_day = base + 39 * 86_400_000;
        let newest = store
            .usage_rows(HistoryResolution::Day, last_day, last_day)
            .unwrap();
        assert!(!newest.is_empty(), "the newest day is still there");
        let oldest = store
            .usage_rows(HistoryResolution::Day, base, base)
            .unwrap();
        assert!(oldest.is_empty(), "the oldest day went first");
        assert_eq!(store.list_devices().unwrap().len(), 2);
    }

    #[test]
    fn trimming_does_nothing_when_the_database_is_small_enough() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[pc_use("a", None, 10)],
                &[],
            ))
            .unwrap();
        store.trim_history(u64::MAX).unwrap();
        assert!(
            !store
                .usage_rows(HistoryResolution::Day, day_start(), day_start())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn deletes_all_history_but_keeps_devices_and_settings() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_of(
                "2026-12-02T10:05:10Z",
                &[pc_use("chrome", Some("example.com"), 1_000)],
                &[DeviceId(1)],
            ))
            .unwrap();
        store.delete_history().unwrap();

        for resolution in [
            HistoryResolution::Minute,
            HistoryResolution::Hour,
            HistoryResolution::Day,
        ] {
            assert!(
                store
                    .usage_rows(resolution, 0, i64::MAX)
                    .unwrap()
                    .is_empty()
            );
            assert!(
                store
                    .presence_rows(resolution, 0, i64::MAX)
                    .unwrap()
                    .is_empty()
            );
            assert!(
                store
                    .top_names(NameKind::Program, resolution, 0, i64::MAX, 10)
                    .unwrap()
                    .is_empty()
            );
        }
        assert_eq!(store.list_devices().unwrap().len(), 2);
        assert_eq!(store.settings().unwrap().history_days, 30);
    }

    fn quality_row(
        resolution: HistoryResolution,
        at_time: &str,
        target: quality::Target,
        requests: u64,
        lost: u64,
    ) -> quality::Row {
        quality::Row {
            resolution,
            bucket_ms: at(at_time).as_millisecond(),
            target,
            totals: quality::Totals {
                requests,
                lost,
                time_sum_us: (requests - lost) * 2_000,
                slowest_us: 2_000 + lost,
            },
        }
    }

    #[test]
    fn adds_echo_request_counts_to_what_is_saved() {
        let store = Store::open_in_memory().unwrap();
        let minute = HistoryResolution::Minute;
        let first = quality_row(minute, "2026-12-02T10:05:00Z", quality::Target::Home, 12, 1);
        let second = quality_row(minute, "2026-12-02T10:05:00Z", quality::Target::Home, 12, 3);
        let other = quality_row(
            minute,
            "2026-12-02T10:05:00Z",
            quality::Target::Internet,
            12,
            0,
        );

        store.record_quality(&[first, other]).unwrap();
        store.record_quality(&[second]).unwrap();

        let rows = store.quality_rows(minute, 0, i64::MAX).unwrap();
        assert_eq!(rows.len(), 2);
        let home = rows
            .iter()
            .find(|row| row.target == quality::Target::Home)
            .unwrap();
        assert_eq!(home.totals.requests, 24);
        assert_eq!(home.totals.lost, 4);
        assert_eq!(home.totals.time_sum_us, 40_000);
        assert_eq!(
            home.totals.slowest_us, 2_003,
            "the slowest of the two, not the sum"
        );
    }

    #[test]
    fn reads_only_the_resolution_and_range_asked_for() {
        let store = Store::open_in_memory().unwrap();
        let minute = HistoryResolution::Minute;
        let hour = HistoryResolution::Hour;
        store
            .record_quality(&[
                quality_row(minute, "2026-12-02T10:05:00Z", quality::Target::Home, 12, 0),
                quality_row(minute, "2026-12-02T11:05:00Z", quality::Target::Home, 12, 0),
                quality_row(hour, "2026-12-02T10:00:00Z", quality::Target::Home, 12, 0),
            ])
            .unwrap();

        let from = at("2026-12-02T10:00:00Z").as_millisecond();
        let rows = store
            .quality_rows(minute, from, from + 3_600_000 - 1)
            .unwrap();

        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].bucket_ms,
            at("2026-12-02T10:05:00Z").as_millisecond()
        );
    }

    #[test]
    fn prunes_trims_and_deletes_echo_request_counts_with_the_history() {
        let store = Store::open_in_memory().unwrap();
        let minute = HistoryResolution::Minute;
        store
            .record_quality(&[
                quality_row(minute, "2026-10-01T10:05:00Z", quality::Target::Home, 12, 0),
                quality_row(minute, "2026-12-02T10:05:00Z", quality::Target::Home, 12, 0),
            ])
            .unwrap();

        store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 7, &TimeZone::UTC))
            .unwrap();
        assert_eq!(store.quality_rows(minute, 0, i64::MAX).unwrap().len(), 1);

        store.delete_history().unwrap();
        assert!(store.quality_rows(minute, 0, i64::MAX).unwrap().is_empty());
    }

    fn speed_test(download: f64) -> NewSpeedTest {
        NewSpeedTest {
            download_mbps: download,
            upload_mbps: 10.0,
            latency_ms: 12.5,
            server: Some("WAW".to_owned()),
        }
    }

    #[test]
    fn saves_speed_tests_and_reads_the_newest_first() {
        let store = Store::open_in_memory().unwrap();
        let first = at("2026-12-02T10:00:00Z").as_millisecond();
        let second = at("2026-12-03T10:00:00Z").as_millisecond();
        store.record_speed_test(first, &speed_test(50.0)).unwrap();
        store.record_speed_test(second, &speed_test(90.0)).unwrap();

        let found = store.speed_tests(10).unwrap();

        assert_eq!(found.len(), 2);
        assert_eq!(found[0].at.as_millisecond(), second);
        assert!((found[0].download_mbps - 90.0).abs() < 1e-9);
        assert_eq!(found[0].server.as_deref(), Some("WAW"));
        assert!(found[0].summary.starts_with("Good for video in 4K"));
        assert_eq!(found[1].at.as_millisecond(), first);
        assert_eq!(store.speed_tests(1).unwrap().len(), 1, "the limit applies");
    }

    #[test]
    fn keeps_only_the_newest_speed_tests() {
        let store = Store::open_in_memory().unwrap();
        let kept = i64::from(speed_test::KEPT);
        for at_ms in 1..=kept + 3 {
            store.record_speed_test(at_ms, &speed_test(10.0)).unwrap();
        }

        let found = store.speed_tests(u32::MAX).unwrap();

        assert_eq!(found.len(), usize::try_from(speed_test::KEPT).unwrap());
        assert_eq!(found.last().unwrap().at.as_millisecond(), 4);
    }

    #[test]
    fn prunes_and_deletes_speed_tests_with_the_history() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_speed_test(
                at("2026-01-01T10:00:00Z").as_millisecond(),
                &speed_test(10.0),
            )
            .unwrap();
        store
            .record_speed_test(
                at("2026-12-02T10:00:00Z").as_millisecond(),
                &speed_test(20.0),
            )
            .unwrap();

        store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 30, &TimeZone::UTC))
            .unwrap();
        assert_eq!(store.speed_tests(10).unwrap().len(), 1);

        store.delete_history().unwrap();
        assert!(store.speed_tests(10).unwrap().is_empty());
    }

    fn file_row(program: &str, description: &str) -> ProgramFileRow {
        ProgramFileRow {
            program: program.to_owned(),
            description: Some(description.to_owned()),
            company: Some("Example Ltd".to_owned()),
            mixed: false,
        }
    }

    fn batch_with_files(minute: &str, program: &str, files: Vec<ProgramFileRow>) -> HistoryBatch {
        let mut batch = batch_of(minute, &[pc_use(program, None, 100)], &[]);
        batch.program_files = files;
        batch
    }

    #[test]
    fn saves_program_files_with_the_history() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_with_files(
                "2026-12-02T10:05:10Z",
                "photoviewer",
                vec![file_row("photoviewer", "Fast Photo Viewer")],
            ))
            .unwrap();

        assert_eq!(
            store.program_files().unwrap(),
            vec![file_row("photoviewer", "Fast Photo Viewer")]
        );
    }

    #[test]
    fn saves_a_changed_program_file_over_the_old_one() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_with_files(
                "2026-12-02T10:05:10Z",
                "setupx",
                vec![file_row("setupx", "Installer for Alpha")],
            ))
            .unwrap();
        let mixed = ProgramFileRow {
            program: "setupx".to_owned(),
            description: None,
            company: None,
            mixed: true,
        };
        store
            .record_history(&batch_with_files(
                "2026-12-02T10:06:10Z",
                "setupx",
                vec![mixed.clone()],
            ))
            .unwrap();

        assert_eq!(store.program_files().unwrap(), vec![mixed]);
    }

    #[test]
    fn forgets_program_files_no_history_refers_to() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_with_files(
                "2026-10-01T10:05:10Z",
                "old-program",
                vec![file_row("old-program", "Old Thing")],
            ))
            .unwrap();
        store
            .record_history(&batch_with_files(
                "2026-12-02T10:05:10Z",
                "new-program",
                vec![file_row("new-program", "New Thing")],
            ))
            .unwrap();
        assert_eq!(store.program_files().unwrap().len(), 2);

        store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 7, &TimeZone::UTC))
            .unwrap();

        assert_eq!(
            store.program_files().unwrap(),
            vec![file_row("new-program", "New Thing")]
        );
    }

    #[test]
    fn deletes_program_files_with_the_history() {
        let store = store_with_two_phones();
        store
            .record_history(&batch_with_files(
                "2026-12-02T10:05:10Z",
                "photoviewer",
                vec![file_row("photoviewer", "Fast Photo Viewer")],
            ))
            .unwrap();

        store.delete_history().unwrap();

        assert!(store.program_files().unwrap().is_empty());
    }

    #[test]
    fn refuses_a_program_file_row_with_nothing_to_show() {
        let store = Store::open_in_memory().unwrap();
        let nothing = ProgramFileRow {
            program: "empty".to_owned(),
            description: None,
            company: None,
            mixed: false,
        };
        let batch = HistoryBatch {
            program_files: vec![nothing],
            ..HistoryBatch::default()
        };
        assert!(store.record_history(&batch).is_err());
    }

    #[test]
    fn sums_what_a_program_moved_and_counts_the_days_it_did() {
        let store = store_with_two_phones();
        for minute in [
            "2026-12-02T10:05:10Z",
            "2026-12-02T18:40:10Z",
            "2026-12-04T09:00:10Z",
        ] {
            store
                .record_history(&batch_of(
                    minute,
                    &[
                        pc_use("Chrome", Some("example.com"), 1_000),
                        pc_use("steam", None, 77),
                    ],
                    &[],
                ))
                .unwrap();
        }
        let from = day_start();
        let to = from + 7 * DAY_MS;
        let chrome = store.program_activity("chrome", from, to).unwrap();
        assert_eq!(chrome.days, 2);
        assert!(chrome.bytes >= 3_000, "{}", chrome.bytes);
        assert_eq!(store.program_activity("nothing", from, to).unwrap().days, 0);
        // Outside the stretch there is nothing.
        let later = store
            .program_activity("chrome", from + 5 * DAY_MS, to)
            .unwrap();
        assert_eq!(later, ProgramActivity::default());
    }

    #[test]
    fn counts_the_lookups_of_a_website_and_of_what_is_below_it() {
        let store = store_with_two_phones();
        let (phone, tv) = (DeviceId(1), DeviceId(2));
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                9,
                &[
                    (phone, "ads.example.com", 3),
                    (phone, "example.com", 2),
                    (tv, "cdn.ads.example.com", 4),
                    (tv, "notexample.com", 9),
                ],
            ))
            .unwrap();
        let (from, to) = (day_start(), day_start() + DAY_MS);
        let names = |text: &[&str]| text.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();

        let all = store
            .lookup_activity(&names(&["example.com"]), None, from, to)
            .unwrap();
        assert_eq!(
            all,
            LookupActivity {
                lookups: 9,
                days: 1
            }
        );
        let tv_only = store
            .lookup_activity(&names(&["ads.example.com"]), Some(tv), from, to)
            .unwrap();
        assert_eq!(tv_only.lookups, 4);
        let two = store
            .lookup_activity(
                &names(&["ads.example.com", "notexample.com"]),
                None,
                from,
                to,
            )
            .unwrap();
        assert_eq!(two.lookups, 3 + 4 + 9);
        let none = store
            .lookup_activity(&names(&["example.org"]), None, from, to)
            .unwrap();
        assert_eq!(none, LookupActivity::default());
    }

    #[test]
    fn an_empty_batch_writes_nothing() {
        let store = store_with_two_phones();
        store.record_history(&HistoryBatch::default()).unwrap();
        assert!(
            store
                .usage_rows(HistoryResolution::Day, 0, i64::MAX)
                .unwrap()
                .is_empty()
        );
    }

    fn lookups_batch(minute: &str, total: u64, named: &[(DeviceId, &str, u32)]) -> HistoryBatch {
        let named: Vec<_> = named
            .iter()
            .map(|(device, name, count)| (*device, *name, *count, 0))
            .collect();
        blocked_batch(minute, (total, 0), &named)
    }

    /// Lookups where some were blocked: `(device, name, asked, blocked)` per pair.
    fn blocked_batch(
        minute: &str,
        (total, blocked): (u64, u64),
        named: &[(DeviceId, &str, u32, u32)],
    ) -> HistoryBatch {
        let mut buffer = HistoryBuffer::new();
        let named: Vec<_> = named
            .iter()
            .map(|(device, name, count, blocked)| DeviceLookup {
                device: *device,
                name,
                count: *count,
                blocked: *blocked,
            })
            .collect();
        buffer.add_lookups(at(minute), Duration::from_secs(60), total, blocked, &named);
        buffer.drain(&TimeZone::UTC)
    }

    fn hour_start() -> i64 {
        at("2026-12-02T10:00:00Z").as_millisecond()
    }

    #[test]
    fn keeps_how_many_lookups_were_blocked_and_lists_the_names_blocked_most() {
        let store = store_with_two_phones();
        let (phone, tv) = (DeviceId(1), DeviceId(2));
        store
            .record_history(&blocked_batch(
                "2026-12-02T10:05:10Z",
                (20, 9),
                &[
                    (phone, "ads.example", 5, 4),
                    (tv, "ads.example", 3, 3),
                    (phone, "news.example", 6, 0),
                    (tv, "track.example", 2, 2),
                ],
            ))
            .unwrap();
        store
            .record_history(&blocked_batch(
                "2026-12-02T10:40:10Z",
                (4, 1),
                &[(phone, "track.example", 1, 1)],
            ))
            .unwrap();

        let blocked = store
            .blocked_names(HistoryResolution::Day, day_start(), day_start(), 10)
            .unwrap();
        let asked = |name: &str, lookups, blocked| AskedName {
            name: name.to_owned(),
            lookups,
            blocked,
        };
        assert_eq!(
            blocked,
            vec![asked("ads.example", 8, 7), asked("track.example", 3, 3)],
            "news.example was never blocked; the devices are added together"
        );
        assert_eq!(
            store
                .blocked_names(HistoryResolution::Hour, hour_start(), hour_start(), 1)
                .unwrap()
                .len(),
            1,
            "the list is cut at the limit"
        );
        let of_phone = store
            .lookups_of_device(phone, HistoryResolution::Day, day_start(), day_start(), 10)
            .unwrap();
        assert_eq!(of_phone[0], asked("news.example", 6, 0));
        assert_eq!(of_phone[1], asked("ads.example", 5, 4));

        let sensor = store
            .sensor_rows(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        assert_eq!((sensor[0].lookups, sensor[0].blocked), (24, 10));
    }

    #[test]
    fn moves_the_blocked_counts_with_the_lookups_when_devices_are_merged() {
        let store = store_with_two_phones();
        let (phone, tv) = (DeviceId(1), DeviceId(2));
        store
            .record_history(&blocked_batch(
                "2026-12-02T10:05:10Z",
                (10, 5),
                &[(phone, "ads.example", 2, 2), (tv, "ads.example", 3, 3)],
            ))
            .unwrap();
        store.merge_devices(phone, tv, true).unwrap();
        let blocked = store
            .blocked_names(HistoryResolution::Day, day_start(), day_start(), 10)
            .unwrap();
        assert_eq!(blocked.len(), 1);
        assert_eq!((blocked[0].lookups, blocked[0].blocked), (5, 5));
    }

    #[test]
    fn adds_lookups_to_the_ones_already_saved_and_lists_them() {
        let store = store_with_two_phones();
        let (phone, tv) = (DeviceId(1), DeviceId(2));
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                7,
                &[
                    (phone, "example.com", 3),
                    (phone, "other.example", 1),
                    (tv, "example.com", 2),
                ],
            ))
            .unwrap();
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:40:10Z",
                4,
                &[(phone, "example.com", 4)],
            ))
            .unwrap();

        let by_device = store
            .lookups_by_device(HistoryResolution::Hour, hour_start(), hour_start())
            .unwrap();
        assert_eq!(by_device, vec![(phone, 8), (tv, 2)]);
        let by_day = store
            .lookups_by_device(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        assert_eq!(by_day, by_device, "the day holds the same lookups");

        let names = store
            .lookups_of_device(
                phone,
                HistoryResolution::Hour,
                hour_start(),
                hour_start(),
                10,
            )
            .unwrap();
        let asked = |name: &str, lookups| AskedName {
            name: name.to_owned(),
            lookups,
            blocked: 0,
        };
        assert_eq!(
            names,
            vec![asked("example.com", 7), asked("other.example", 1)]
        );
        let one = store
            .lookups_of_device(
                phone,
                HistoryResolution::Hour,
                hour_start(),
                hour_start(),
                1,
            )
            .unwrap();
        assert_eq!(one.len(), 1, "the list is cut at the limit");

        let sensor = store
            .sensor_rows(HistoryResolution::Hour, hour_start(), hour_start())
            .unwrap();
        assert_eq!((sensor[0].measured_ms, sensor[0].lookups), (120_000, 11));
        let minutes = store
            .sensor_rows(
                HistoryResolution::Minute,
                hour_start(),
                hour_start() + 3_599_000,
            )
            .unwrap();
        assert_eq!(minutes.len(), 2, "sensor time is kept by the minute");
        assert!(
            store
                .lookups_by_device(HistoryResolution::Minute, 0, i64::MAX)
                .unwrap()
                .is_empty(),
            "names are not kept by the minute"
        );
    }

    #[test]
    fn saves_lookups_under_the_device_it_was_merged_into_and_skips_unknown_devices() {
        let store = store_with_two_phones();
        let (phone, same_phone) = (DeviceId(1), DeviceId(2));
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                9,
                &[
                    (phone, "example.com", 2),
                    (same_phone, "example.com", 3),
                    (DeviceId(99), "example.com", 4),
                ],
            ))
            .unwrap();
        store.merge_devices(phone, same_phone, true).unwrap();
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:06:10Z",
                1,
                &[(same_phone, "example.com", 1)],
            ))
            .unwrap();

        let by_device = store
            .lookups_by_device(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        assert_eq!(
            by_device,
            vec![(phone, 6)],
            "2 + 3 moved by the merge + 1 later"
        );
        let sensor = store
            .sensor_rows(HistoryResolution::Day, day_start(), day_start())
            .unwrap();
        assert_eq!(sensor[0].lookups, 10, "the total counts every lookup");
    }

    #[test]
    fn lists_who_asked_for_which_names_since_a_time() {
        let store = store_with_two_phones();
        store
            .record_history(&lookups_batch(
                "2026-12-01T10:05:10Z",
                1,
                &[(DeviceId(1), "old.example", 1)],
            ))
            .unwrap();
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                2,
                &[
                    (DeviceId(2), "dns.google", 1),
                    (DeviceId(2), "example.com", 1),
                ],
            ))
            .unwrap();
        let mut pairs = store.lookup_pairs_since(hour_start()).unwrap();
        pairs.sort();
        assert_eq!(
            pairs,
            vec![
                (DeviceId(2), "dns.google".to_owned()),
                (DeviceId(2), "example.com".to_owned()),
            ]
        );
    }

    #[test]
    fn prunes_lookups_and_forgets_names_nothing_uses_any_more() {
        let store = store_with_two_phones();
        store
            .record_history(&lookups_batch(
                "2026-10-01T10:05:10Z",
                1,
                &[(DeviceId(1), "old.example", 1)],
            ))
            .unwrap();
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                1,
                &[(DeviceId(1), "new.example", 1)],
            ))
            .unwrap();
        store
            .prune_history(&cutoffs(at("2026-12-02T12:00:00Z"), 7, &TimeZone::UTC))
            .unwrap();

        let rows = store.lookup_pairs_since(0).unwrap();
        assert_eq!(rows, vec![(DeviceId(1), "new.example".to_owned())]);
        let sensor = store
            .sensor_rows(HistoryResolution::Day, 0, i64::MAX)
            .unwrap();
        assert_eq!(sensor.len(), 1, "old sensor rows went too");
        let names: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM history_names", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            names, 1,
            "the old name is not kept without a row that uses it"
        );
    }

    #[test]
    fn trims_and_deletes_lookups_with_the_rest_of_the_history() {
        let store = store_with_two_phones();
        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                1,
                &[(DeviceId(1), "example.com", 1)],
            ))
            .unwrap();
        store.trim_history(0).unwrap();
        assert!(store.lookup_pairs_since(0).unwrap().is_empty());
        assert!(
            store
                .sensor_rows(HistoryResolution::Day, 0, i64::MAX)
                .unwrap()
                .is_empty()
        );

        store
            .record_history(&lookups_batch(
                "2026-12-02T10:05:10Z",
                1,
                &[(DeviceId(1), "example.com", 1)],
            ))
            .unwrap();
        store.delete_history().unwrap();
        assert!(store.lookup_pairs_since(0).unwrap().is_empty());
        assert!(
            store
                .sensor_rows(HistoryResolution::Day, 0, i64::MAX)
                .unwrap()
                .is_empty()
        );
        let names: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM history_names", [], |row| row.get(0))
            .unwrap();
        assert_eq!(names, 0);
    }
}
