use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use rusqlite_migration::{M, Migrations};
use spiderred_core::api::{Settings, UpdateSettingsRequest};
use spiderred_core::devices::{Sighting, StoredDetail, StoredDevice, StoredIp};
use spiderred_core::discovery::{DeviceHint, HintSource};
use spiderred_core::model::{DeviceId, DeviceName, MacAddress};

use crate::control;
use crate::error::StoreError;
use crate::history;
use crate::lists::ListFiles;

/// `last_seen` values are written at most this often per device and address.
const LAST_SEEN_WRITE_INTERVAL_MS: i64 = 60_000;

/// An address of a device is forgotten when it was not seen for this long: a week.
const ADDRESS_KEPT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

const MIGRATION_LIST: &[M<'static>] = &[
    M::up(include_str!("../migrations/0001_init.sql")),
    M::up(include_str!("../migrations/0002_settings.sql")),
    M::up(include_str!("../migrations/0003_device_details.sql")),
    M::up(include_str!("../migrations/0004_notify_setting.sql")),
    M::up(include_str!("../migrations/0005_device_merge.sql")),
    M::up(include_str!("../migrations/0006_history.sql")),
    M::up(include_str!("../migrations/0007_program_files.sql")),
    M::up(include_str!("../migrations/0008_weekly_digest.sql")),
    M::up(include_str!("../migrations/0009_dns_sensor.sql")),
    M::up(include_str!("../migrations/0010_lookup_history.sql")),
    M::up(include_str!("../migrations/0011_check_updates.sql")),
    M::up(include_str!("../migrations/0012_blocking.sql")),
    M::up(include_str!("../migrations/0013_lookup_filter.sql")),
    M::up(include_str!("../migrations/0014_block_lists.sql")),
    M::up(include_str!("../migrations/0015_device_rules.sql")),
    M::up(include_str!("../migrations/0016_router.sql")),
    M::up(include_str!("../migrations/0017_home_network.sql")),
    M::up(include_str!("../migrations/0018_search_on_by_default.sql")),
    M::up(include_str!("../migrations/0019_quality.sql")),
    M::up(include_str!("../migrations/0020_speed_tests.sql")),
    M::up(include_str!("../migrations/0021_blocked_lookups.sql")),
    M::up(include_str!("../migrations/0022_live_interval.sql")),
];
const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_LIST);

/// What came of asking to merge two devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// The second device is now part of the first.
    Merged {
        /// The first device as it is now.
        device: Box<StoredDevice>,
        /// The rules of the second device moved to the first.
        rules_moved: bool,
    },
    /// One of the two devices does not exist.
    UnknownDevice,
    /// Both exist, but they are the same device or one was merged into another before.
    NotMergeable,
    /// A device has a rule, and only an administrator may move rules.
    NeedsAdmin,
}

/// How many connections only read. A long read, such as a year of history, takes one of them
/// and leaves the others and the writer free.
const READERS: usize = 3;

/// The device database. Cheap to share: wrap in an `Arc`.
///
/// One connection writes and a few read (the file is in WAL mode, so reads and the write do not
/// wait for each other). A database in memory has no readers: the writer does everything.
pub struct Store {
    connection: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    pub(crate) lists: ListFiles,
    /// Held while a new copy of a block list is written, so two saves never overlap.
    pub(crate) list_saves: Mutex<()>,
}

impl Store {
    /// Opens (creating if needed) the database file and brings the schema up to date.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open(path)?;
        connection.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        Self::finish_open(&mut connection)?;
        let readers = (0..READERS)
            .map(|_| Self::open_reader(path).map(Mutex::new))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            connection: Mutex::new(connection),
            readers,
            lists: ListFiles::beside(path),
            list_saves: Mutex::new(()),
        })
    }

    /// Opens a private in-memory database. For tests.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let mut connection = Connection::open_in_memory()?;
        Self::finish_open(&mut connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
            readers: Vec::new(),
            lists: ListFiles::in_memory(),
            list_saves: Mutex::new(()),
        })
    }

    /// A connection that can only read. Opened after the schema is current.
    fn open_reader(path: &Path) -> Result<Connection, StoreError> {
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.busy_timeout(std::time::Duration::from_millis(5000))?;
        Ok(connection)
    }

    fn finish_open(connection: &mut Connection) -> Result<(), StoreError> {
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.busy_timeout(std::time::Duration::from_millis(5000))?;
        MIGRATIONS.to_latest(connection)?;
        crate::lists::seed(connection)?;
        Ok(())
    }

    /// Makes every write fail until it is allowed again, like a full or locked disk. For tests.
    #[cfg(feature = "testing")]
    pub fn refuse_writes(&self, refuse: bool) -> Result<(), StoreError> {
        self.connection()
            .pragma_update(None, "query_only", refuse)?;
        Ok(())
    }

    /// Makes the rules unreadable until they are shown again, like a damaged table. For tests.
    #[cfg(feature = "testing")]
    pub fn hide_rules(&self, hidden: bool) -> Result<(), StoreError> {
        let statement = if hidden {
            "ALTER TABLE rules RENAME TO rules_hidden"
        } else {
            "ALTER TABLE rules_hidden RENAME TO rules"
        };
        self.connection().execute_batch(statement)?;
        Ok(())
    }

    /// The connection that writes. Everything that changes the database goes through it.
    pub(crate) fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A connection for reading: one that is free, or the first one when all are busy. The
    /// writer when the database is in memory.
    pub(crate) fn read(&self) -> MutexGuard<'_, Connection> {
        for reader in &self.readers {
            match reader.try_lock() {
                Ok(guard) => return guard,
                Err(TryLockError::Poisoned(poisoned)) => return poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => {}
            }
        }
        self.readers
            .first()
            .unwrap_or(&self.connection)
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Saves what the last poll saw, in one transaction. Returns the hardware addresses of the
    /// devices that were not known before.
    ///
    /// New devices and addresses are always inserted. `last_seen` is refreshed only for
    /// confirmed sightings, and at most once per minute, to keep disk writes low.
    pub fn record_sightings(
        &self,
        sightings: &[Sighting],
        now: Timestamp,
    ) -> Result<Vec<MacAddress>, StoreError> {
        let now_ms = now.as_millisecond();
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let mut inserted = Vec::new();
        for sighting in sightings {
            let mac = sighting.mac.to_string();
            let added = transaction
                .prepare_cached(
                    "INSERT INTO devices (mac, first_seen_ms, last_seen_ms) VALUES (?1, ?2, ?2) \
                 ON CONFLICT (mac) DO NOTHING",
                )?
                .execute(params![mac, now_ms])?;
            if added == 1 {
                inserted.push(sighting.mac);
            }
            // A device that was merged into another is saved under the other one.
            let device_id: i64 = transaction
                .prepare_cached("SELECT COALESCE(merged_into, id) FROM devices WHERE mac = ?1")?
                .query_row([&mac], |row| row.get(0))?;

            if sighting.confirmed {
                transaction
                    .prepare_cached(
                        "UPDATE devices SET last_seen_ms = ?2 \
                         WHERE id = ?1 AND last_seen_ms <= ?2 - ?3",
                    )?
                    .execute(params![device_id, now_ms, LAST_SEEN_WRITE_INTERVAL_MS])?;
            }
            for ip in &sighting.ips {
                let sql = if sighting.confirmed {
                    "INSERT INTO device_ips (device_id, ip, last_seen_ms) VALUES (?1, ?2, ?3) \
                     ON CONFLICT (device_id, ip) DO UPDATE SET last_seen_ms = ?3 \
                     WHERE last_seen_ms <= ?3 - ?4"
                } else {
                    "INSERT INTO device_ips (device_id, ip, last_seen_ms) VALUES (?1, ?2, ?3) \
                     ON CONFLICT (device_id, ip) DO NOTHING"
                };
                let mut statement = transaction.prepare_cached(sql)?;
                if sighting.confirmed {
                    statement.execute(params![
                        device_id,
                        ip.to_string(),
                        now_ms,
                        LAST_SEEN_WRITE_INTERVAL_MS
                    ])?;
                } else {
                    statement.execute(params![device_id, ip.to_string(), now_ms])?;
                }
            }
        }
        transaction.commit()?;
        Ok(inserted)
    }

    /// Forgets the addresses of devices that were not seen for [`ADDRESS_KEPT_MS`], except the
    /// newest address of each device, so an offline device still shows where it was. Returns how
    /// many were forgotten. Phones and PCs get a new IPv6 address every day, so without this the
    /// list grows for ever and is read every few seconds.
    pub fn forget_old_addresses(&self, now: Timestamp) -> Result<usize, StoreError> {
        let before_ms = now.as_millisecond().saturating_sub(ADDRESS_KEPT_MS);
        let connection = self.connection();
        let forgotten = connection.execute(
            "DELETE FROM device_ips WHERE last_seen_ms < ?1 AND EXISTS (\
             SELECT 1 FROM device_ips newer WHERE newer.device_id = device_ips.device_id \
             AND (newer.last_seen_ms > device_ips.last_seen_ms \
             OR (newer.last_seen_ms = device_ips.last_seen_ms AND newer.ip > device_ips.ip)))",
            [before_ms],
        )?;
        Ok(forgotten)
    }

    /// Saves what devices said about themselves, in one transaction. Each hint belongs to the
    /// device with the given hardware address; hints for unknown devices are skipped.
    ///
    /// A source that sends a new name replaces its old one. A source that sends no name keeps
    /// the old one.
    pub fn record_hints(
        &self,
        hints: &[(MacAddress, DeviceHint)],
        now: Timestamp,
    ) -> Result<(), StoreError> {
        let now_ms = now.as_millisecond();
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        for (mac, hint) in hints {
            let device_id: Option<i64> = transaction
                .prepare_cached("SELECT COALESCE(merged_into, id) FROM devices WHERE mac = ?1")?
                .query_row([mac.to_string()], |row| row.get(0))
                .map(Some)
                .or_else(|error| match error {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })?;
            let Some(device_id) = device_id else {
                continue;
            };

            if hint.name.is_some() || hint.model.is_some() {
                transaction
                    .prepare_cached(
                        "INSERT INTO device_details (device_id, source, name, model, seen_ms) \
                         VALUES (?1, ?2, ?3, ?4, ?5) \
                         ON CONFLICT (device_id, source) DO UPDATE SET \
                         name = COALESCE(excluded.name, name), \
                         model = COALESCE(excluded.model, model), \
                         seen_ms = excluded.seen_ms",
                    )?
                    .execute(params![
                        device_id,
                        hint.source.as_str(),
                        hint.name,
                        hint.model,
                        now_ms
                    ])?;
            }
            for service in &hint.services {
                transaction
                    .prepare_cached(
                        "INSERT INTO device_services (device_id, service, seen_ms) \
                         VALUES (?1, ?2, ?3) \
                         ON CONFLICT (device_id, service) DO UPDATE SET seen_ms = excluded.seen_ms",
                    )?
                    .execute(params![device_id, service, now_ms])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// All devices with their remembered addresses and details, oldest first.
    pub fn list_devices(&self) -> Result<Vec<StoredDevice>, StoreError> {
        let connection = self.read();
        read_devices(&connection, None)
    }

    /// One device with its remembered addresses and details. `None` for an id that does not
    /// exist or that was merged into another device.
    pub fn device(&self, id: DeviceId) -> Result<Option<StoredDevice>, StoreError> {
        let connection = self.read();
        Ok(read_devices(&connection, Some(id))?.into_iter().next())
    }

    /// Makes `other` part of `keep`: its addresses, details and services move over, and its
    /// hardware address (and every address merged into it before) now belongs to `keep`.
    ///
    /// The kept device keeps its own name, or takes the other one's if it has none. It starts
    /// at the earlier first sighting and ends at the later last one. Everything happens in one
    /// transaction. There is no way back yet.
    ///
    /// Moving rules changes what is blocked, so when either device has a rule and `admin` is
    /// `false` nothing happens and the answer is [`MergeOutcome::NeedsAdmin`]. The rules are
    /// looked at inside the transaction, so a rule made a moment ago counts.
    pub fn merge_devices(
        &self,
        keep: DeviceId,
        other: DeviceId,
        admin: bool,
    ) -> Result<MergeOutcome, StoreError> {
        let mut connection = self.connection();
        let rules_moved = {
            let transaction = connection.transaction()?;
            let read = |id: DeviceId| -> Result<Option<MergeRow>, rusqlite::Error> {
                transaction
                    .query_row(
                        "SELECT merged_into IS NOT NULL, user_name, first_seen_ms, last_seen_ms \
                         FROM devices WHERE id = ?1",
                        [id.0],
                        |row| {
                            Ok(MergeRow {
                                merged: row.get(0)?,
                                user_name: row.get(1)?,
                                first_seen_ms: row.get(2)?,
                                last_seen_ms: row.get(3)?,
                            })
                        },
                    )
                    .optional()
            };
            let (Some(kept), Some(absorbed)) = (read(keep)?, read(other)?) else {
                return Ok(MergeOutcome::UnknownDevice);
            };
            if keep == other || kept.merged || absorbed.merged {
                return Ok(MergeOutcome::NotMergeable);
            }
            let rules_moved =
                control::has_rules(&transaction, keep)? || control::has_rules(&transaction, other)?;
            if rules_moved && !admin {
                return Ok(MergeOutcome::NeedsAdmin);
            }

            transaction.execute(
                "INSERT INTO device_ips (device_id, ip, last_seen_ms) \
                 SELECT ?1, ip, last_seen_ms FROM device_ips WHERE device_id = ?2 \
                 ON CONFLICT (device_id, ip) DO UPDATE SET \
                 last_seen_ms = MAX(last_seen_ms, excluded.last_seen_ms)",
                params![keep.0, other.0],
            )?;
            transaction.execute("DELETE FROM device_ips WHERE device_id = ?1", [other.0])?;
            // What the kept device already says about itself wins over what the other says.
            transaction.execute(
                "INSERT OR IGNORE INTO device_details (device_id, source, name, model, seen_ms) \
                 SELECT ?1, source, name, model, seen_ms FROM device_details WHERE device_id = ?2",
                params![keep.0, other.0],
            )?;
            transaction.execute("DELETE FROM device_details WHERE device_id = ?1", [other.0])?;
            transaction.execute(
                "INSERT INTO device_services (device_id, service, seen_ms) \
                 SELECT ?1, service, seen_ms FROM device_services WHERE device_id = ?2 \
                 ON CONFLICT (device_id, service) DO UPDATE SET \
                 seen_ms = MAX(seen_ms, excluded.seen_ms)",
                params![keep.0, other.0],
            )?;
            transaction.execute(
                "DELETE FROM device_services WHERE device_id = ?1",
                [other.0],
            )?;
            history::move_presence(&transaction, keep, other)?;
            history::move_lookups(&transaction, keep, other)?;
            control::move_rules(&transaction, keep, other)?;

            transaction.execute(
                "UPDATE devices SET user_name = ?2, first_seen_ms = ?3, last_seen_ms = ?4 \
                 WHERE id = ?1",
                params![
                    keep.0,
                    kept.user_name.or(absorbed.user_name),
                    kept.first_seen_ms.min(absorbed.first_seen_ms),
                    kept.last_seen_ms.max(absorbed.last_seen_ms),
                ],
            )?;
            transaction.execute(
                "UPDATE devices SET merged_into = ?1, user_name = NULL WHERE id = ?2",
                params![keep.0, other.0],
            )?;
            // Entries merged into the other one earlier now belong to the kept device.
            transaction.execute(
                "UPDATE devices SET merged_into = ?1 WHERE merged_into = ?2",
                params![keep.0, other.0],
            )?;
            transaction.commit()?;
            rules_moved
        };
        let merged = read_devices(&connection, Some(keep))?.into_iter().next();
        Ok(
            merged.map_or(MergeOutcome::UnknownDevice, |device| MergeOutcome::Merged {
                device: Box::new(device),
                rules_moved,
            }),
        )
    }

    /// Sets or clears the user's name for a device. `Ok(None)` means no such device.
    pub fn rename_device(
        &self,
        id: DeviceId,
        name: Option<&DeviceName>,
    ) -> Result<Option<StoredDevice>, StoreError> {
        let connection = self.connection();
        let changed = connection.execute(
            "UPDATE devices SET user_name = ?2 WHERE id = ?1 AND merged_into IS NULL",
            params![id.0, name.map(DeviceName::as_str)],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(read_devices(&connection, Some(id))?.into_iter().next())
    }

    /// The saved settings. A fresh database has "Search my network" off.
    pub fn settings(&self) -> Result<Settings, StoreError> {
        let connection = self.read();
        let settings = connection
            .prepare_cached(
                "SELECT discovery_enabled, notify_new_devices, history_days, weekly_digest, \
                 dns_sensor, check_updates, quality_check, live_interval_secs FROM settings \
                 WHERE id = 1",
            )?
            .query_row([], read_settings)?;
        Ok(settings)
    }

    /// Saves the fields that are present in `change` and returns the settings as they are now.
    pub fn update_settings(&self, change: &UpdateSettingsRequest) -> Result<Settings, StoreError> {
        let connection = self.connection();
        let settings = connection
            .prepare_cached(
                "UPDATE settings SET discovery_enabled = COALESCE(?1, discovery_enabled), \
                 notify_new_devices = COALESCE(?2, notify_new_devices), \
                 history_days = COALESCE(?3, history_days), \
                 weekly_digest = COALESCE(?4, weekly_digest), \
                 dns_sensor = COALESCE(?5, dns_sensor), \
                 check_updates = COALESCE(?6, check_updates), \
                 quality_check = COALESCE(?7, quality_check), \
                 live_interval_secs = COALESCE(?8, live_interval_secs) \
                 WHERE id = 1 RETURNING discovery_enabled, notify_new_devices, history_days, \
                 weekly_digest, dns_sensor, check_updates, quality_check, live_interval_secs",
            )?
            .query_row(
                params![
                    change.discovery_enabled,
                    change.notify_new_devices,
                    change.history_days,
                    change.weekly_digest,
                    change.dns_sensor,
                    change.check_updates,
                    change.quality_check,
                    change.live_interval_secs
                ],
                read_settings,
            )?;
        Ok(settings)
    }

    /// The week the weekly summary was last sent or skipped for, as the start of that week.
    /// `None` when it never was.
    pub fn digest_week(&self) -> Result<Option<Timestamp>, StoreError> {
        let connection = self.read();
        let ms: Option<i64> = connection
            .prepare_cached("SELECT digest_week_ms FROM settings WHERE id = 1")?
            .query_row([], |row| row.get(0))?;
        ms.map(timestamp).transpose()
    }

    /// Remembers that the weekly summary is done for the week that starts at `week`.
    pub fn set_digest_week(&self, week: Timestamp) -> Result<(), StoreError> {
        let connection = self.connection();
        connection
            .prepare_cached("UPDATE settings SET digest_week_ms = ?1 WHERE id = 1")?
            .execute(params![week.as_millisecond()])?;
        Ok(())
    }
}

fn read_settings(row: &rusqlite::Row<'_>) -> rusqlite::Result<Settings> {
    Ok(Settings {
        discovery_enabled: row.get(0)?,
        notify_new_devices: row.get(1)?,
        history_days: row.get(2)?,
        weekly_digest: row.get(3)?,
        dns_sensor: row.get(4)?,
        check_updates: row.get(5)?,
        quality_check: row.get(6)?,
        live_interval_secs: row.get(7)?,
    })
}

/// The parts of a device row that merging needs.
struct MergeRow {
    merged: bool,
    user_name: Option<String>,
    first_seen_ms: i64,
    last_seen_ms: i64,
}

struct DeviceRow {
    id: i64,
    mac: String,
    user_name: Option<String>,
    first_seen_ms: i64,
    last_seen_ms: i64,
}

fn read_devices(
    connection: &Connection,
    only: Option<DeviceId>,
) -> Result<Vec<StoredDevice>, StoreError> {
    let filter = only.map(|id| id.0);
    let rows: Vec<DeviceRow> = connection
        .prepare_cached(
            "SELECT id, mac, user_name, first_seen_ms, last_seen_ms FROM devices \
             WHERE merged_into IS NULL AND (?1 IS NULL OR id = ?1) ORDER BY id",
        )?
        .query_map([filter], |row| {
            Ok(DeviceRow {
                id: row.get(0)?,
                mac: row.get(1)?,
                user_name: row.get(2)?,
                first_seen_ms: row.get(3)?,
                last_seen_ms: row.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut other_macs_by_device = read_other_macs(connection, filter)?;
    let mut ips_by_device = read_ips(connection, filter)?;
    let mut details_by_device = read_details(connection, filter)?;
    let mut services_by_device = read_services(connection, filter)?;

    rows.into_iter()
        .map(|row| {
            Ok(StoredDevice {
                id: DeviceId(row.id),
                mac: row
                    .mac
                    .parse::<MacAddress>()
                    .map_err(|_| StoreError::Corrupt(format!("bad MAC address {:?}", row.mac)))?,
                other_macs: other_macs_by_device.remove(&row.id).unwrap_or_default(),
                user_name: row.user_name,
                first_seen: timestamp(row.first_seen_ms)?,
                last_seen: timestamp(row.last_seen_ms)?,
                ips: ips_by_device.remove(&row.id).unwrap_or_default(),
                details: details_by_device.remove(&row.id).unwrap_or_default(),
                services: services_by_device.remove(&row.id).unwrap_or_default(),
            })
        })
        .collect()
}

fn read_other_macs(
    connection: &Connection,
    filter: Option<i64>,
) -> Result<HashMap<i64, Vec<MacAddress>>, StoreError> {
    let mut other_macs_by_device: HashMap<i64, Vec<MacAddress>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT merged_into, mac FROM devices \
         WHERE merged_into IS NOT NULL AND (?1 IS NULL OR merged_into = ?1) ORDER BY id",
    )?;
    let merged_rows = statement.query_map([filter], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for merged_row in merged_rows {
        let (device_id, mac_text) = merged_row?;
        let mac = mac_text
            .parse::<MacAddress>()
            .map_err(|_| StoreError::Corrupt(format!("bad MAC address {mac_text:?}")))?;
        other_macs_by_device.entry(device_id).or_default().push(mac);
    }
    Ok(other_macs_by_device)
}

fn read_ips(
    connection: &Connection,
    filter: Option<i64>,
) -> Result<HashMap<i64, Vec<StoredIp>>, StoreError> {
    let mut ips_by_device: HashMap<i64, Vec<StoredIp>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT device_id, ip, last_seen_ms FROM device_ips \
         WHERE (?1 IS NULL OR device_id = ?1) ORDER BY device_id, ip",
    )?;
    let ip_rows = statement.query_map([filter], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for ip_row in ip_rows {
        let (device_id, ip_text, last_seen_ms) = ip_row?;
        let ip: IpAddr = ip_text
            .parse()
            .map_err(|_| StoreError::Corrupt(format!("bad IP address {ip_text:?}")))?;
        ips_by_device.entry(device_id).or_default().push(StoredIp {
            ip,
            last_seen: timestamp(last_seen_ms)?,
        });
    }
    Ok(ips_by_device)
}

fn read_details(
    connection: &Connection,
    filter: Option<i64>,
) -> Result<HashMap<i64, Vec<StoredDetail>>, StoreError> {
    let mut details_by_device: HashMap<i64, Vec<StoredDetail>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT device_id, source, name, model FROM device_details \
         WHERE (?1 IS NULL OR device_id = ?1) ORDER BY device_id, source",
    )?;
    let detail_rows = statement.query_map([filter], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
        ))
    })?;
    for detail_row in detail_rows {
        let (device_id, source_text, name, model) = detail_row?;
        let source = HintSource::parse(&source_text)
            .ok_or_else(|| StoreError::Corrupt(format!("bad hint source {source_text:?}")))?;
        details_by_device
            .entry(device_id)
            .or_default()
            .push(StoredDetail {
                source,
                name,
                model,
            });
    }
    Ok(details_by_device)
}

fn read_services(
    connection: &Connection,
    filter: Option<i64>,
) -> Result<HashMap<i64, Vec<String>>, StoreError> {
    let mut services_by_device: HashMap<i64, Vec<String>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT device_id, service FROM device_services \
         WHERE (?1 IS NULL OR device_id = ?1) ORDER BY device_id, service",
    )?;
    let service_rows = statement.query_map([filter], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for service_row in service_rows {
        let (device_id, service) = service_row?;
        services_by_device
            .entry(device_id)
            .or_default()
            .push(service);
    }
    Ok(services_by_device)
}

fn timestamp(ms: i64) -> Result<Timestamp, StoreError> {
    Timestamp::from_millisecond(ms).map_err(|_| StoreError::Corrupt(format!("bad timestamp {ms}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTER: MacAddress = MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]);
    const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);

    fn ts(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
    }

    fn sighting(mac: MacAddress, ips: &[&str], confirmed: bool) -> Sighting {
        Sighting {
            mac,
            ips: ips.iter().map(|ip| ip.parse().unwrap()).collect(),
            confirmed,
            is_this_pc: false,
        }
    }

    /// A database file in a folder that is removed when the test ends.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("spiderred-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }

        fn open(&self) -> Store {
            Store::open(&self.0.join("spiderred.db")).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Runs `work` on another thread and fails the test when it does not finish in time.
    fn finishes<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(work());
        });
        result
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the call is stuck")
    }

    #[test]
    fn reads_while_all_but_one_reader_is_busy() {
        let scratch = Scratch::new("readers-busy");
        let store = std::sync::Arc::new(scratch.open());
        let _busy: Vec<_> = store.readers[1..]
            .iter()
            .map(|reader| reader.lock().unwrap())
            .collect();

        let reader = std::sync::Arc::clone(&store);
        let devices = finishes(move || reader.list_devices().unwrap());

        assert!(devices.is_empty());
    }

    #[test]
    fn waits_for_a_reader_when_every_one_is_busy() {
        let scratch = Scratch::new("readers-all-busy");
        let store = std::sync::Arc::new(scratch.open());
        let busy: Vec<_> = store
            .readers
            .iter()
            .map(|reader| reader.lock().unwrap())
            .collect();

        let reader = std::sync::Arc::clone(&store);
        let (done, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(reader.list_devices().unwrap());
        });
        assert!(
            answered
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "no reader is free yet"
        );
        drop(busy);

        let devices = answered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the read goes on when a reader is free");
        assert!(devices.is_empty());
    }

    #[test]
    fn reads_the_last_saved_answer_while_a_write_is_open() {
        let scratch = Scratch::new("write-open");
        let store = std::sync::Arc::new(scratch.open());
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(5_000))
            .unwrap();
        // A write that has not finished: it holds the writer.
        let writing = store.connection();
        writing.execute_batch("BEGIN IMMEDIATE").unwrap();
        writing
            .execute("UPDATE devices SET user_name = 'half done'", [])
            .unwrap();

        let reader = std::sync::Arc::clone(&store);
        let devices = finishes(move || reader.list_devices().unwrap());
        writing.execute_batch("ROLLBACK").unwrap();

        assert_eq!(devices.len(), 1);
        assert_eq!(
            devices[0].user_name, None,
            "what was saved before, not the half done write"
        );
    }

    #[test]
    fn reads_what_was_just_written() {
        let scratch = Scratch::new("read-after-write");
        let store = scratch.open();
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(5_000))
            .unwrap();
        let id = store.list_devices().unwrap()[0].id;

        store
            .rename_device(id, Some(&DeviceName::parse("Anna phone").unwrap()))
            .unwrap();

        assert_eq!(
            store.list_devices().unwrap()[0].user_name.as_deref(),
            Some("Anna phone")
        );
    }

    #[test]
    fn a_reader_cannot_write() {
        let scratch = Scratch::new("reader-readonly");
        let store = scratch.open();
        let reader = store.readers[0].lock().unwrap();
        assert!(reader.execute("DELETE FROM devices", []).is_err());
    }

    #[test]
    fn forgets_addresses_that_were_not_seen_for_a_week_but_keeps_the_newest_one() {
        let store = Store::open_in_memory().unwrap();
        let day = 86_400_000;
        let now = ts(30 * day);
        // The phone has an old address from a month ago and a new one from yesterday.
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();
        store
            .record_sightings(&[sighting(PHONE, &["fd00::1"], true)], ts(29 * day))
            .unwrap();
        // The laptop has not been seen for a month: its newest address stays.
        store
            .record_sightings(
                &[sighting(PHONE_B, &["192.168.1.30", "192.168.1.31"], true)],
                ts(day),
            )
            .unwrap();
        store
            .record_sightings(&[sighting(PHONE_B, &["192.168.1.31"], true)], ts(2 * day))
            .unwrap();

        let forgotten = store.forget_old_addresses(now).unwrap();

        assert_eq!(forgotten, 2);
        let devices = store.list_devices().unwrap();
        let ips = |mac: MacAddress| -> Vec<String> {
            devices
                .iter()
                .find(|device| device.mac == mac)
                .unwrap()
                .ips
                .iter()
                .map(|stored| stored.ip.to_string())
                .collect()
        };
        assert_eq!(ips(PHONE), ["fd00::1"]);
        assert_eq!(ips(PHONE_B), ["192.168.1.31"]);
    }

    #[test]
    fn keeps_addresses_seen_within_the_week() {
        let store = Store::open_in_memory().unwrap();
        let day = 86_400_000;
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();
        store
            .record_sightings(&[sighting(PHONE, &["fd00::1"], true)], ts(3 * day))
            .unwrap();

        assert_eq!(store.forget_old_addresses(ts(6 * day)).unwrap(), 0);
        assert_eq!(store.list_devices().unwrap()[0].ips.len(), 2);
    }

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().unwrap();
    }

    #[test]
    fn keeps_what_devices_said_about_themselves_when_the_router_source_is_added() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
        Migrations::from_slice(MIGRATION_LIST)
            .to_version(&mut connection, 15)
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO devices (id, mac, first_seen_ms, last_seen_ms) \
                     VALUES (1, 'da:a1:19:00:00:01', 0, 0); \
                 INSERT INTO device_details (device_id, source, name, model, seen_ms) \
                     VALUES (1, 'mdns', 'Galaxy S23', 'SM-S911B', 5), (1, 'dns', 'phone', NULL, 6); \
                 INSERT INTO device_services (device_id, service, seen_ms) \
                     VALUES (1, '_googlecast._tcp', 7);",
            )
            .unwrap();

        MIGRATIONS.to_latest(&mut connection).unwrap();

        let rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM device_details", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 2);
        let model: Option<String> = connection
            .query_row(
                "SELECT model FROM device_details WHERE source = 'mdns'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(model.as_deref(), Some("SM-S911B"));
        connection
            .execute(
                "INSERT INTO device_details (device_id, source, name, seen_ms) \
                 VALUES (1, 'router', 'Galaxy-S23', 8)",
                [],
            )
            .unwrap();
        assert!(
            connection
                .execute(
                    "INSERT INTO device_details (device_id, source, name, seen_ms) \
                     VALUES (1, 'other', 'x', 9)",
                    [],
                )
                .is_err()
        );
        // The device still owns its rows: deleting it takes them along.
        connection
            .execute("DELETE FROM devices WHERE id = 1", [])
            .unwrap();
        let left: i64 = connection
            .query_row("SELECT COUNT(*) FROM device_details", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn keeps_the_rules_and_their_names_when_the_device_rule_table_is_made() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
        Migrations::from_slice(MIGRATION_LIST)
            .to_version(&mut connection, 14)
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO devices (id, mac, first_seen_ms, last_seen_ms) \
                     VALUES (1, 'da:a1:19:00:00:01', 0, 0); \
                 INSERT INTO rules (kind, program, action, mode, timing, created_ms) \
                     VALUES ('program', 'chrome', 'block', 'enforce', 'always', 10); \
                 INSERT INTO rules (kind, device_id, action, mode, timing, created_ms, \
                                    blocked_lookups) \
                     VALUES ('websites', 1, 'block', 'watch_only', 'always', 20, 7); \
                 INSERT INTO rule_names (rule_id, position, name) \
                     VALUES (2, 0, 'b.example'), (2, 1, 'a.example'); \
                 INSERT INTO rules (kind, program, action, mode, timing, created_ms) \
                     VALUES ('program', 'gone', 'block', 'enforce', 'always', 30); \
                 DELETE FROM rules WHERE program = 'gone';",
            )
            .unwrap();

        MIGRATIONS.to_latest(&mut connection).unwrap();

        let names: Vec<String> = connection
            .prepare("SELECT name FROM rule_names WHERE rule_id = 2 ORDER BY position")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(names, ["b.example", "a.example"]);
        let (rules, lookups): (i64, i64) = connection
            .query_row(
                "SELECT COUNT(*), SUM(blocked_lookups) FROM rules",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((rules, lookups), (2, 7));
        // Ids are never used twice, even the id of a rule that was deleted.
        connection
            .execute(
                "INSERT INTO rules (kind, device_id, action, mode, timing, created_ms) \
                 VALUES ('device', 1, 'block', 'enforce', 'always', 40)",
                [],
            )
            .unwrap();
        let new_id: i64 = connection
            .query_row("SELECT MAX(id) FROM rules", [], |row| row.get(0))
            .unwrap();
        assert_eq!(new_id, 4);
        // A second rule that blocks the same device is refused, and so is a bad row.
        assert!(
            connection
                .execute(
                    "INSERT INTO rules (kind, device_id, action, mode, timing, created_ms) \
                     VALUES ('device', 1, 'block', 'enforce', 'always', 50)",
                    [],
                )
                .is_err()
        );
        assert!(
            connection
                .execute(
                    "INSERT INTO rules (kind, device_id, action, mode, timing, created_ms) \
                     VALUES ('device', 1, 'allow', 'enforce', 'always', 50)",
                    [],
                )
                .is_err()
        );
    }

    #[test]
    fn saves_new_device_with_addresses() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(
                &[sighting(ROUTER, &["192.168.1.1", "fe80::1"], true)],
                ts(1_000),
            )
            .unwrap();

        let devices = store.list_devices().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].mac, ROUTER);
        assert_eq!(devices[0].first_seen, ts(1_000));
        assert_eq!(devices[0].last_seen, ts(1_000));
        assert_eq!(devices[0].user_name, None);
        assert_eq!(devices[0].ips.len(), 2);
    }

    #[test]
    fn writes_last_seen_at_most_once_a_minute() {
        let store = Store::open_in_memory().unwrap();
        let seen = [sighting(ROUTER, &["192.168.1.1"], true)];
        store.record_sightings(&seen, ts(0)).unwrap();

        store.record_sightings(&seen, ts(30_000)).unwrap();
        assert_eq!(store.list_devices().unwrap()[0].last_seen, ts(0));

        store.record_sightings(&seen, ts(60_000)).unwrap();
        let device = &store.list_devices().unwrap()[0];
        assert_eq!(device.last_seen, ts(60_000));
        assert_eq!(device.ips[0].last_seen, ts(60_000));
        assert_eq!(device.first_seen, ts(0));
    }

    #[test]
    fn stale_sightings_add_devices_but_do_not_refresh_last_seen() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();

        store
            .record_sightings(
                &[sighting(PHONE, &["192.168.1.20", "192.168.1.21"], false)],
                ts(120_000),
            )
            .unwrap();

        let device = &store.list_devices().unwrap()[0];
        assert_eq!(device.last_seen, ts(0), "stale does not count as seen");
        assert_eq!(device.ips.len(), 2, "but new addresses are remembered");
    }

    #[test]
    fn renames_and_clears_name() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();
        let id = store.list_devices().unwrap()[0].id;

        let name = DeviceName::parse("Anna's phone").unwrap();
        let renamed = store.rename_device(id, Some(&name)).unwrap().unwrap();
        assert_eq!(renamed.user_name.as_deref(), Some("Anna's phone"));
        assert_eq!(renamed.ips.len(), 1);

        let cleared = store.rename_device(id, None).unwrap().unwrap();
        assert_eq!(cleared.user_name, None);
    }

    #[test]
    fn rename_of_unknown_device_returns_none() {
        let store = Store::open_in_memory().unwrap();
        let name = DeviceName::parse("x").unwrap();
        assert!(
            store
                .rename_device(DeviceId(42), Some(&name))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn settings_start_with_search_on_for_a_new_install() {
        let store = Store::open_in_memory().unwrap();
        let expected = Settings {
            discovery_enabled: true,
            ..Settings::default()
        };
        assert_eq!(store.settings().unwrap(), expected);
    }

    #[test]
    fn keeps_search_off_for_an_install_that_has_run_before() {
        let mut connection = Connection::open_in_memory().unwrap();
        Migrations::from_slice(MIGRATION_LIST)
            .to_version(&mut connection, 17)
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO devices (id, mac, first_seen_ms, last_seen_ms) \
                     VALUES (1, 'da:a1:19:00:00:01', 0, 0);",
            )
            .unwrap();

        MIGRATIONS.to_latest(&mut connection).unwrap();

        let on: bool = connection
            .query_row("SELECT discovery_enabled FROM settings", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(!on);
    }

    #[test]
    fn saves_settings_when_updated() {
        let store = Store::open_in_memory().unwrap();
        let on = UpdateSettingsRequest {
            discovery_enabled: Some(true),
            ..UpdateSettingsRequest::default()
        };
        assert!(store.update_settings(&on).unwrap().discovery_enabled);
        assert!(store.settings().unwrap().discovery_enabled);

        let off = UpdateSettingsRequest {
            discovery_enabled: Some(false),
            ..UpdateSettingsRequest::default()
        };
        assert!(!store.update_settings(&off).unwrap().discovery_enabled);
        assert!(!store.settings().unwrap().discovery_enabled);
    }

    #[test]
    fn new_device_alerts_start_on_and_change_independently() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.settings().unwrap().notify_new_devices);

        let off = UpdateSettingsRequest {
            notify_new_devices: Some(false),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&off).unwrap();
        assert!(!saved.notify_new_devices);
        assert!(saved.discovery_enabled, "the other setting is untouched");
        assert!(!store.settings().unwrap().notify_new_devices);
    }

    #[test]
    fn keeps_history_for_a_month_until_told_otherwise() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.settings().unwrap().history_days, 30);

        let year = UpdateSettingsRequest {
            history_days: Some(365),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&year).unwrap();
        assert_eq!(saved.history_days, 365);
        assert!(saved.notify_new_devices, "the other settings are untouched");
        assert_eq!(store.settings().unwrap().history_days, 365);
    }

    #[test]
    fn the_weekly_summary_starts_off_and_changes_independently() {
        let store = Store::open_in_memory().unwrap();
        assert!(!store.settings().unwrap().weekly_digest);

        let on = UpdateSettingsRequest {
            weekly_digest: Some(true),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&on).unwrap();
        assert!(saved.weekly_digest);
        assert!(saved.notify_new_devices, "the other settings are untouched");
        assert_eq!(saved.history_days, 30);
        assert!(store.settings().unwrap().weekly_digest);

        let other = UpdateSettingsRequest {
            history_days: Some(7),
            ..UpdateSettingsRequest::default()
        };
        assert!(store.update_settings(&other).unwrap().weekly_digest);
    }

    #[test]
    fn the_speed_reading_starts_at_two_seconds_and_changes_independently() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.settings().unwrap().live_interval_secs, 2);

        let slower = UpdateSettingsRequest {
            live_interval_secs: Some(5),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&slower).unwrap();
        assert_eq!(saved.live_interval_secs, 5);
        assert!(saved.quality_check, "the other settings are untouched");

        let other = UpdateSettingsRequest {
            history_days: Some(7),
            ..UpdateSettingsRequest::default()
        };
        assert_eq!(store.update_settings(&other).unwrap().live_interval_secs, 5);
    }

    #[test]
    fn the_quality_check_starts_on_and_changes_independently() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.settings().unwrap().quality_check);

        let off = UpdateSettingsRequest {
            quality_check: Some(false),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&off).unwrap();
        assert!(!saved.quality_check);
        assert!(saved.check_updates, "the other settings are untouched");

        let other = UpdateSettingsRequest {
            history_days: Some(7),
            ..UpdateSettingsRequest::default()
        };
        assert!(!store.update_settings(&other).unwrap().quality_check);
    }

    #[test]
    fn the_dns_sensor_starts_off_and_changes_independently() {
        let store = Store::open_in_memory().unwrap();
        assert!(!store.settings().unwrap().dns_sensor);

        let on = UpdateSettingsRequest {
            dns_sensor: Some(true),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&on).unwrap();
        assert!(saved.dns_sensor);
        assert!(!saved.weekly_digest, "the other settings are untouched");
        assert!(store.settings().unwrap().dns_sensor);

        let other = UpdateSettingsRequest {
            history_days: Some(7),
            ..UpdateSettingsRequest::default()
        };
        assert!(store.update_settings(&other).unwrap().dns_sensor);
    }

    #[test]
    fn looking_for_new_versions_starts_on_and_changes_independently() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.settings().unwrap().check_updates, "on by default");

        let off = UpdateSettingsRequest {
            check_updates: Some(false),
            ..UpdateSettingsRequest::default()
        };
        let saved = store.update_settings(&off).unwrap();
        assert!(!saved.check_updates);
        assert!(!saved.dns_sensor, "the other settings are untouched");
        assert!(!store.settings().unwrap().check_updates);

        let other = UpdateSettingsRequest {
            history_days: Some(7),
            ..UpdateSettingsRequest::default()
        };
        assert!(!store.update_settings(&other).unwrap().check_updates);
    }

    #[test]
    fn remembers_the_week_the_summary_is_done_for() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.digest_week().unwrap(), None);

        let monday = "2026-11-30T00:00:00Z".parse().unwrap();
        store.set_digest_week(monday).unwrap();
        assert_eq!(store.digest_week().unwrap(), Some(monday));

        let next = "2026-12-07T00:00:00Z".parse().unwrap();
        store.set_digest_week(next).unwrap();
        assert_eq!(store.digest_week().unwrap(), Some(next));
        assert!(
            !store.settings().unwrap().weekly_digest,
            "the marker is not a setting"
        );
    }

    #[test]
    fn the_database_refuses_a_number_of_days_that_is_not_a_choice() {
        let store = Store::open_in_memory().unwrap();
        let odd = UpdateSettingsRequest {
            history_days: Some(45),
            ..UpdateSettingsRequest::default()
        };
        assert!(store.update_settings(&odd).is_err());
        assert_eq!(store.settings().unwrap().history_days, 30);
    }

    #[test]
    fn reports_which_devices_are_new() {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();
        assert_eq!(first, [PHONE]);

        let again = store
            .record_sightings(
                &[
                    sighting(PHONE, &["192.168.1.20"], true),
                    sighting(ROUTER, &["192.168.1.1"], true),
                ],
                ts(1_000),
            )
            .unwrap();
        assert_eq!(again, [ROUTER], "the phone was known already");
    }

    #[test]
    fn leaves_settings_unchanged_when_the_update_is_empty() {
        let store = Store::open_in_memory().unwrap();
        let on = UpdateSettingsRequest {
            discovery_enabled: Some(true),
            ..UpdateSettingsRequest::default()
        };
        store.update_settings(&on).unwrap();

        let result = store
            .update_settings(&UpdateSettingsRequest::default())
            .unwrap();
        assert!(result.discovery_enabled);
    }

    fn hint(source: HintSource, name: Option<&str>, model: Option<&str>) -> DeviceHint {
        DeviceHint {
            ip: "192.168.1.20".parse().unwrap(),
            source,
            name: name.map(str::to_owned),
            model: model.map(str::to_owned),
            services: vec!["_googlecast._tcp".to_owned()],
        }
    }

    fn store_with_phone() -> Store {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(&[sighting(PHONE, &["192.168.1.20"], true)], ts(0))
            .unwrap();
        store
    }

    #[test]
    fn saves_what_a_device_said_about_itself() {
        let store = store_with_phone();
        store
            .record_hints(
                &[
                    (
                        PHONE,
                        hint(HintSource::Mdns, Some("Galaxy S23"), Some("SM-S911B")),
                    ),
                    (PHONE, hint(HintSource::Netbios, Some("GALAXY"), None)),
                ],
                ts(5_000),
            )
            .unwrap();

        let device = &store.list_devices().unwrap()[0];
        assert_eq!(device.details.len(), 2);
        let mdns = device
            .details
            .iter()
            .find(|d| d.source == HintSource::Mdns)
            .unwrap();
        assert_eq!(mdns.name.as_deref(), Some("Galaxy S23"));
        assert_eq!(mdns.model.as_deref(), Some("SM-S911B"));
        assert_eq!(device.services, ["_googlecast._tcp"]);
    }

    #[test]
    fn a_new_name_replaces_the_old_one_but_a_missing_one_keeps_it() {
        let store = store_with_phone();
        let save =
            |hint: DeviceHint, at: i64| store.record_hints(&[(PHONE, hint)], ts(at)).unwrap();
        save(hint(HintSource::Mdns, Some("Old name"), Some("Model A")), 1);
        save(hint(HintSource::Mdns, None, Some("Model B")), 2);

        let detail = store.list_devices().unwrap()[0].details[0].clone();
        assert_eq!(detail.name.as_deref(), Some("Old name"));
        assert_eq!(detail.model.as_deref(), Some("Model B"));

        save(hint(HintSource::Mdns, Some("New name"), None), 3);
        let detail = store.list_devices().unwrap()[0].details[0].clone();
        assert_eq!(detail.name.as_deref(), Some("New name"));
    }

    #[test]
    fn skips_hints_for_unknown_devices_and_empty_hints() {
        let store = store_with_phone();
        store
            .record_hints(
                &[
                    (ROUTER, hint(HintSource::Mdns, Some("Ghost"), None)),
                    (PHONE, hint(HintSource::Dns, None, None)),
                ],
                ts(1),
            )
            .unwrap();
        let devices = store.list_devices().unwrap();
        assert_eq!(devices.len(), 1);
        assert!(
            devices[0].details.is_empty(),
            "a hint with no name or model is not saved"
        );
        assert_eq!(
            devices[0].services,
            ["_googlecast._tcp"],
            "but its services are"
        );
    }

    const PHONE_B: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x02]);
    const PHONE_C: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x03]);

    /// Three devices: the router (id 1) and two phones (ids 2 and 3).
    fn store_with_two_phones() -> Store {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(
                &[
                    sighting(ROUTER, &["192.168.1.1"], true),
                    sighting(PHONE, &["192.168.1.20"], true),
                ],
                ts(1_000),
            )
            .unwrap();
        store
            .record_sightings(&[sighting(PHONE_B, &["192.168.1.21"], true)], ts(5_000))
            .unwrap();
        store
    }

    fn merged(outcome: MergeOutcome) -> StoredDevice {
        match outcome {
            MergeOutcome::Merged { device, .. } => *device,
            other => panic!("expected a merge, got {other:?}"),
        }
    }

    #[test]
    fn merges_two_devices_into_one() {
        let store = store_with_two_phones();
        let outcome = store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap();

        let device = merged(outcome);
        assert_eq!(device.id, DeviceId(2));
        assert_eq!(device.mac, PHONE);
        assert_eq!(device.other_macs, [PHONE_B]);
        assert_eq!(device.first_seen, ts(1_000));
        assert_eq!(device.last_seen, ts(5_000));
        let mut ips: Vec<String> = device.ips.iter().map(|ip| ip.ip.to_string()).collect();
        ips.sort();
        assert_eq!(ips, ["192.168.1.20", "192.168.1.21"]);

        let listed = store.list_devices().unwrap();
        assert_eq!(listed.len(), 2, "the router and the merged phone");
        assert!(listed.iter().all(|d| d.id != DeviceId(3)));
    }

    #[test]
    fn keeps_the_name_of_the_kept_device_or_takes_the_other_one() {
        let store = store_with_two_phones();
        let name = |text: &str| DeviceName::parse(text).unwrap();
        store
            .rename_device(DeviceId(3), Some(&name("Anna phone")))
            .unwrap();
        let device = merged(store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap());
        assert_eq!(
            device.user_name.as_deref(),
            Some("Anna phone"),
            "taken from the other"
        );

        let store = store_with_two_phones();
        store
            .rename_device(DeviceId(2), Some(&name("Kept")))
            .unwrap();
        store
            .rename_device(DeviceId(3), Some(&name("Dropped")))
            .unwrap();
        let device = merged(store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap());
        assert_eq!(device.user_name.as_deref(), Some("Kept"));
    }

    #[test]
    fn moves_what_the_other_device_said_about_itself() {
        let store = store_with_two_phones();
        let hint = |source, name: &str| DeviceHint {
            ip: "192.168.1.21".parse().unwrap(),
            source,
            name: Some(name.to_owned()),
            model: None,
            services: vec!["_ipp._tcp".to_owned()],
        };
        store
            .record_hints(
                &[
                    (PHONE, hint(HintSource::Mdns, "Kept name")),
                    (PHONE_B, hint(HintSource::Mdns, "Other name")),
                    (PHONE_B, hint(HintSource::Netbios, "OTHER")),
                ],
                ts(6_000),
            )
            .unwrap();

        let device = merged(store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap());
        let name_of = |source| {
            device
                .details
                .iter()
                .find(|d| d.source == source)
                .and_then(|d| d.name.as_deref())
        };
        assert_eq!(
            name_of(HintSource::Mdns),
            Some("Kept name"),
            "the kept one wins"
        );
        assert_eq!(
            name_of(HintSource::Netbios),
            Some("OTHER"),
            "the rest moves over"
        );
        assert_eq!(device.services, ["_ipp._tcp"]);
    }

    #[test]
    fn later_sightings_of_the_merged_address_update_the_kept_device() {
        let store = store_with_two_phones();
        store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap();

        let inserted = store
            .record_sightings(&[sighting(PHONE_B, &["192.168.1.99"], true)], ts(200_000))
            .unwrap();
        assert!(inserted.is_empty(), "not a new device");

        let listed = store.list_devices().unwrap();
        assert_eq!(listed.len(), 2);
        let phone = listed.iter().find(|d| d.id == DeviceId(2)).unwrap();
        assert_eq!(phone.last_seen, ts(200_000));
        assert!(
            phone
                .ips
                .iter()
                .any(|ip| ip.ip.to_string() == "192.168.1.99")
        );
    }

    #[test]
    fn hints_for_the_merged_address_land_on_the_kept_device() {
        let store = store_with_two_phones();
        store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap();
        store
            .record_hints(
                &[(PHONE_B, hint(HintSource::Dns, Some("phone"), None))],
                ts(7_000),
            )
            .unwrap();
        let phone = store
            .list_devices()
            .unwrap()
            .into_iter()
            .find(|d| d.id == DeviceId(2))
            .unwrap();
        assert_eq!(phone.details.len(), 1);
    }

    #[test]
    fn merging_again_moves_everything_to_the_final_device() {
        let store = store_with_two_phones();
        store
            .record_sightings(&[sighting(PHONE_C, &["192.168.1.22"], true)], ts(6_000))
            .unwrap();
        store.merge_devices(DeviceId(3), DeviceId(4), true).unwrap();
        let device = merged(store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap());

        assert_eq!(
            device.other_macs.len(),
            2,
            "both earlier entries belong to it now"
        );
        assert!(device.other_macs.contains(&PHONE_B) && device.other_macs.contains(&PHONE_C));
        assert_eq!(store.list_devices().unwrap().len(), 2);
    }

    #[test]
    fn refuses_to_merge_what_cannot_be_merged() {
        let store = store_with_two_phones();
        assert_eq!(
            store.merge_devices(DeviceId(2), DeviceId(2), true).unwrap(),
            MergeOutcome::NotMergeable
        );
        assert_eq!(
            store
                .merge_devices(DeviceId(2), DeviceId(99), true)
                .unwrap(),
            MergeOutcome::UnknownDevice
        );
        assert_eq!(
            store
                .merge_devices(DeviceId(99), DeviceId(2), true)
                .unwrap(),
            MergeOutcome::UnknownDevice
        );
        store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap();
        assert_eq!(
            store.merge_devices(DeviceId(1), DeviceId(3), true).unwrap(),
            MergeOutcome::NotMergeable,
            "device 3 was merged already"
        );
        assert_eq!(
            store.merge_devices(DeviceId(3), DeviceId(1), true).unwrap(),
            MergeOutcome::NotMergeable
        );
    }

    #[test]
    fn a_failed_merge_changes_nothing() {
        let store = store_with_two_phones();
        let before = store.list_devices().unwrap();
        store
            .merge_devices(DeviceId(2), DeviceId(99), true)
            .unwrap();
        assert_eq!(store.list_devices().unwrap(), before);
    }

    #[test]
    fn a_merged_entry_cannot_be_renamed() {
        let store = store_with_two_phones();
        store.merge_devices(DeviceId(2), DeviceId(3), true).unwrap();
        let name = DeviceName::parse("Nope").unwrap();
        assert_eq!(store.rename_device(DeviceId(3), Some(&name)).unwrap(), None);
    }
}
