use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use rusqlite::{Connection, params};
use rusqlite_migration::{M, Migrations};
use spiderred_core::api::{Settings, UpdateSettingsRequest};
use spiderred_core::devices::{Sighting, StoredDetail, StoredDevice, StoredIp};
use spiderred_core::discovery::{DeviceHint, HintSource};
use spiderred_core::model::{DeviceId, DeviceName, MacAddress};

use crate::error::StoreError;

/// `last_seen` values are written at most this often per device and address.
const LAST_SEEN_WRITE_INTERVAL_MS: i64 = 60_000;

const MIGRATION_LIST: &[M<'static>] = &[
    M::up(include_str!("../migrations/0001_init.sql")),
    M::up(include_str!("../migrations/0002_settings.sql")),
    M::up(include_str!("../migrations/0003_device_details.sql")),
    M::up(include_str!("../migrations/0004_notify_setting.sql")),
];
const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_LIST);

/// The device database. Cheap to share: wrap in an `Arc`.
pub struct Store {
    connection: Mutex<Connection>,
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
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Opens a private in-memory database. For tests.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let mut connection = Connection::open_in_memory()?;
        Self::finish_open(&mut connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn finish_open(connection: &mut Connection) -> Result<(), StoreError> {
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.busy_timeout(std::time::Duration::from_millis(5000))?;
        MIGRATIONS.to_latest(connection)?;
        Ok(())
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection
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
            let device_id: i64 = transaction
                .prepare_cached("SELECT id FROM devices WHERE mac = ?1")?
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
                .prepare_cached("SELECT id FROM devices WHERE mac = ?1")?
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
        let connection = self.connection();
        read_devices(&connection, None)
    }

    /// Sets or clears the user's name for a device. `Ok(None)` means no such device.
    pub fn rename_device(
        &self,
        id: DeviceId,
        name: Option<&DeviceName>,
    ) -> Result<Option<StoredDevice>, StoreError> {
        let connection = self.connection();
        let changed = connection.execute(
            "UPDATE devices SET user_name = ?2 WHERE id = ?1",
            params![id.0, name.map(DeviceName::as_str)],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(read_devices(&connection, Some(id))?.into_iter().next())
    }

    /// The saved settings. A fresh database has "Search my network" off.
    pub fn settings(&self) -> Result<Settings, StoreError> {
        let connection = self.connection();
        let settings = connection
            .prepare_cached(
                "SELECT discovery_enabled, notify_new_devices FROM settings WHERE id = 1",
            )?
            .query_row([], |row| {
                Ok(Settings {
                    discovery_enabled: row.get(0)?,
                    notify_new_devices: row.get(1)?,
                })
            })?;
        Ok(settings)
    }

    /// Saves the fields that are present in `change` and returns the settings as they are now.
    pub fn update_settings(&self, change: &UpdateSettingsRequest) -> Result<Settings, StoreError> {
        let connection = self.connection();
        let settings = connection
            .prepare_cached(
                "UPDATE settings SET discovery_enabled = COALESCE(?1, discovery_enabled), \
                 notify_new_devices = COALESCE(?2, notify_new_devices) \
                 WHERE id = 1 RETURNING discovery_enabled, notify_new_devices",
            )?
            .query_row(
                params![change.discovery_enabled, change.notify_new_devices],
                |row| {
                    Ok(Settings {
                        discovery_enabled: row.get(0)?,
                        notify_new_devices: row.get(1)?,
                    })
                },
            )?;
        Ok(settings)
    }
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
             WHERE (?1 IS NULL OR id = ?1) ORDER BY id",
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

    rows.into_iter()
        .map(|row| {
            Ok(StoredDevice {
                id: DeviceId(row.id),
                mac: row
                    .mac
                    .parse::<MacAddress>()
                    .map_err(|_| StoreError::Corrupt(format!("bad MAC address {:?}", row.mac)))?,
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

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().unwrap();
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
    fn settings_start_with_search_off() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.settings().unwrap(), Settings::default());
        assert!(!store.settings().unwrap().discovery_enabled);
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
        assert!(!saved.discovery_enabled, "the other setting is untouched");
        assert!(!store.settings().unwrap().notify_new_devices);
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
}
