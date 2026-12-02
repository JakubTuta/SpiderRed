//! Decides when a new device deserves a notification.
//!
//! A device counts as new when it is saved for the first time. That is also what happens to
//! every device on the very first run, and to every device that "Search my network" finds for
//! the first time. Those are not news, so the announcer stays quiet until the inventory has
//! settled:
//!
//! - nothing is announced in the first poll after the server starts, and
//! - while "Search my network" is on, nothing is announced until the first complete search
//!   since the server started (or since the switch was turned on) has been saved.
//!
//! After that, a device that was never seen before is announced, with the name it gave itself
//! once a running search has had the chance to ask for it.

use spiderred_core::alerts::{AlertDevice, NewDeviceAlert};
use spiderred_core::api::{Device, Settings};
use spiderred_core::model::MacAddress;
use tokio::sync::{broadcast, watch};

use crate::alert_log::AlertLog;

/// How far the quiet first search has come.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchBaseline {
    /// The first complete search since search was switched on has not ended yet.
    Pending,
    /// It ended, and the devices it found are saved by the next poll.
    Ended,
    /// Its devices are saved. Later devices are news.
    Done,
}

/// Tracks new devices and sends [`NewDeviceAlert`]s.
pub(crate) struct Announcer {
    settings: watch::Receiver<Settings>,
    alerts: broadcast::Sender<NewDeviceAlert>,
    log: AlertLog,
    first_poll_done: bool,
    search: SearchBaseline,
    was_enabled: bool,
    /// New devices that are not announced yet.
    waiting: Vec<MacAddress>,
}

impl Announcer {
    pub(crate) fn new(
        settings: watch::Receiver<Settings>,
        alerts: broadcast::Sender<NewDeviceAlert>,
        log: AlertLog,
    ) -> Self {
        Self {
            settings,
            alerts,
            log,
            first_poll_done: false,
            search: SearchBaseline::Pending,
            was_enabled: false,
            waiting: Vec::new(),
        }
    }

    /// Whether search is on. When it was just switched on (or the server started with it on),
    /// the first search will find devices that were always there, so it starts a new quiet
    /// period.
    fn search_is_on(&mut self) -> bool {
        let enabled = self.settings.borrow().discovery_enabled;
        if enabled && !self.was_enabled {
            self.search = SearchBaseline::Pending;
        }
        self.was_enabled = enabled;
        enabled
    }

    /// A poll saved devices. `inserted` are the ones that were not known before.
    pub(crate) fn saved(&mut self, inserted: Vec<MacAddress>) {
        let enabled = self.search_is_on();
        let settled = self.first_poll_done && (!enabled || self.search == SearchBaseline::Done);
        if settled {
            self.waiting.extend(inserted);
        }
        self.first_poll_done = true;
        if enabled && self.search == SearchBaseline::Ended {
            self.search = SearchBaseline::Done;
        }
    }

    /// A search ended. `completed` is `false` when it was cut short.
    pub(crate) fn search_ended(&mut self, completed: bool) {
        let enabled = self.search_is_on();
        if completed && enabled && self.search == SearchBaseline::Pending {
            self.search = SearchBaseline::Ended;
        }
    }

    /// Sends the alert for the waiting devices, unless the person turned alerts off or a search
    /// is still running (it may be about to learn their names).
    pub(crate) fn announce(&mut self, devices: &[Device], searching: bool) {
        if self.waiting.is_empty() {
            return;
        }
        if !self.settings.borrow().notify_new_devices {
            self.waiting.clear();
            return;
        }
        if searching {
            return;
        }
        let new_devices: Vec<AlertDevice> = self
            .waiting
            .drain(..)
            .filter_map(|mac| {
                let mac = mac.to_string();
                devices.iter().find(|device| device.mac == mac)
            })
            .map(|device| AlertDevice {
                name: device.discovered_name.clone(),
                vendor: device.vendor.clone(),
            })
            .collect();
        if new_devices.is_empty() {
            return;
        }
        tracing::info!(
            devices = new_devices.len(),
            "new devices joined the network"
        );
        let alert = NewDeviceAlert {
            devices: new_devices,
        };
        if let Some(text) = alert.toast_text() {
            self.log.push(text.title, text.body);
        }
        // Nobody listening is normal: the desktop app reads the log instead.
        let _ = self.alerts.send(alert);
    }
}
