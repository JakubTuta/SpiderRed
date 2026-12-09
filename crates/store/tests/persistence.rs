//! The database must survive being closed and opened again.

use std::path::PathBuf;

use jiff::Timestamp;
use spiderred_core::api::UpdateSettingsRequest;
use spiderred_core::devices::Sighting;
use spiderred_core::model::{DeviceName, MacAddress};
use spiderred_store::Store;

/// A scratch folder removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("spiderred-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn keeps_devices_and_names_after_reopening() {
    let dir = TempDir::new("persist");
    // The folder does not exist yet: `open` must create it.
    let path = dir.0.join("nested").join("spiderred.db");
    let mac = MacAddress::new([0xda, 0xa1, 0x19, 0, 0, 1]);
    let now = Timestamp::from_millisecond(5_000).unwrap();

    {
        let store = Store::open(&path).unwrap();
        let sighting = Sighting {
            mac,
            ips: vec!["192.168.1.20".parse().unwrap()],
            confirmed: true,
            is_this_pc: false,
        };
        store.record_sightings(&[sighting], now).unwrap();
        let id = store.list_devices().unwrap()[0].id;
        store
            .rename_device(id, Some(&DeviceName::parse("Kitchen tablet").unwrap()))
            .unwrap();
    }

    let store = Store::open(&path).unwrap();
    let devices = store.list_devices().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].mac, mac);
    assert_eq!(devices[0].user_name.as_deref(), Some("Kitchen tablet"));
    assert_eq!(devices[0].ips.len(), 1);
}

#[test]
fn keeps_settings_after_reopening() {
    let dir = TempDir::new("settings");
    let path = dir.0.join("spiderred.db");

    {
        let store = Store::open(&path).unwrap();
        assert!(store.settings().unwrap().discovery_enabled);
        store
            .update_settings(&UpdateSettingsRequest {
                discovery_enabled: Some(false),
                ..UpdateSettingsRequest::default()
            })
            .unwrap();
    }

    // No device was saved, and the migration that turns search on must not run again.
    let store = Store::open(&path).unwrap();
    assert!(!store.settings().unwrap().discovery_enabled);
}
