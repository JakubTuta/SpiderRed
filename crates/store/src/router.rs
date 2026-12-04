//! The router SpiderRed reads its list of devices from (ADR-035): which one, the user name, and
//! the password in sealed form.
//!
//! The password arrives here already sealed by Windows. This module never sees it as text, and
//! no function here puts the sealed bytes into anything that leaves the service.

use jiff::Timestamp;
use rusqlite::{OptionalExtension, params};
use spiderred_core::api::ConnectorKind;
use spiderred_core::discovery::HintSource;
use spiderred_core::model::MacAddress;

use crate::error::StoreError;
use crate::store::Store;

/// What is saved about the connected router, without the password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterConnection {
    /// The kind of router.
    pub connector: ConnectorKind,
    /// The router's hardware address when it was connected. Nothing is ever sent to a router
    /// with another one.
    pub router_mac: MacAddress,
    /// The user name for the router's API.
    pub user: String,
    /// The router said no to the password. Nothing is sent until somebody connects again.
    pub refused: bool,
    /// When it was connected.
    pub created: Timestamp,
}

impl Store {
    /// Saves the connected router, replacing the one before it. `password_sealed` is what
    /// [`NetSource::protect_secret`](spiderred_core::net_source::NetSource::protect_secret) made
    /// of the password. Saving clears a refusal: a new password gets a new try.
    pub fn save_router_connection(
        &self,
        connector: ConnectorKind,
        router_mac: MacAddress,
        user: &str,
        password_sealed: &[u8],
        now: Timestamp,
    ) -> Result<(), StoreError> {
        self.connection().execute(
            "INSERT INTO router_connection \
             (id, connector, router_mac, user_name, password_sealed, refused, created_ms) \
             VALUES (1, ?1, ?2, ?3, ?4, 0, ?5) \
             ON CONFLICT (id) DO UPDATE SET \
             connector = excluded.connector, router_mac = excluded.router_mac, \
             user_name = excluded.user_name, password_sealed = excluded.password_sealed, \
             refused = 0, created_ms = excluded.created_ms",
            params![
                connector.as_str(),
                router_mac.to_string(),
                user,
                password_sealed,
                now.as_millisecond()
            ],
        )?;
        Ok(())
    }

    /// The connected router, if any. The password is not part of it.
    pub fn router_connection(&self) -> Result<Option<RouterConnection>, StoreError> {
        let row = self
            .connection()
            .query_row(
                "SELECT connector, router_mac, user_name, refused, created_ms \
                 FROM router_connection WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((connector, mac, user, refused, created_ms)) = row else {
            return Ok(None);
        };
        // A connector this version does not know (a newer one wrote it) is no connection.
        let Some(connector) = ConnectorKind::parse(&connector) else {
            return Ok(None);
        };
        let router_mac = mac
            .parse()
            .map_err(|_| StoreError::Corrupt("bad router address".to_owned()))?;
        let created = Timestamp::from_millisecond(created_ms)
            .map_err(|_| StoreError::Corrupt("bad router time".to_owned()))?;
        Ok(Some(RouterConnection {
            connector,
            router_mac,
            user,
            refused,
            created,
        }))
    }

    /// The sealed password, for the poller that opens it. Nothing else asks for it.
    pub fn router_password_sealed(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self
            .connection()
            .query_row(
                "SELECT password_sealed FROM router_connection WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Notes that the router refused the user name or password, so nothing is sent again until
    /// somebody connects again. Even after a restart.
    pub fn mark_router_refused(&self) -> Result<(), StoreError> {
        self.connection()
            .execute("UPDATE router_connection SET refused = 1 WHERE id = 1", [])?;
        Ok(())
    }

    /// Forgets the router: the password and every name it gave to a device. Returns whether
    /// there was one.
    pub fn forget_router(&self) -> Result<bool, StoreError> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let removed = transaction.execute("DELETE FROM router_connection", [])?;
        transaction.execute(
            "DELETE FROM device_details WHERE source = ?1",
            [HintSource::Router.as_str()],
        )?;
        transaction.commit()?;
        Ok(removed > 0)
    }
}

#[cfg(test)]
mod tests {
    use spiderred_core::devices::Sighting;
    use spiderred_core::discovery::DeviceHint;

    use super::*;

    const ROUTER: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
    const PHONE: MacAddress = MacAddress::new([0xda, 0xa1, 0x19, 0x00, 0x00, 0x01]);

    fn at(milliseconds: i64) -> Timestamp {
        Timestamp::from_millisecond(milliseconds).unwrap()
    }

    #[test]
    fn has_no_router_until_one_is_saved() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.router_connection().unwrap(), None);
        assert_eq!(store.router_password_sealed().unwrap(), None);
        assert!(!store.forget_router().unwrap());
    }

    #[test]
    fn saves_the_router_and_hands_back_everything_but_the_password() {
        let store = Store::open_in_memory().unwrap();
        store
            .save_router_connection(
                ConnectorKind::Halny,
                ROUTER,
                "apiuser",
                b"sealed",
                at(5_000),
            )
            .unwrap();
        let saved = store.router_connection().unwrap().unwrap();
        assert_eq!(saved.connector, ConnectorKind::Halny);
        assert_eq!(saved.router_mac, ROUTER);
        assert_eq!(saved.user, "apiuser");
        assert!(!saved.refused);
        assert_eq!(saved.created, at(5_000));
        assert_eq!(
            store.router_password_sealed().unwrap().as_deref(),
            Some(&b"sealed"[..])
        );
    }

    #[test]
    fn keeps_one_router_and_a_new_save_replaces_it_and_clears_a_refusal() {
        let store = Store::open_in_memory().unwrap();
        store
            .save_router_connection(ConnectorKind::Halny, ROUTER, "apiuser", b"one", at(1))
            .unwrap();
        store.mark_router_refused().unwrap();
        assert!(store.router_connection().unwrap().unwrap().refused);

        store
            .save_router_connection(ConnectorKind::Halny, PHONE, "admin", b"two", at(2))
            .unwrap();
        let saved = store.router_connection().unwrap().unwrap();
        assert_eq!(saved.router_mac, PHONE);
        assert_eq!(saved.user, "admin");
        assert!(!saved.refused, "a new password gets a new try");
        assert_eq!(
            store.router_password_sealed().unwrap().as_deref(),
            Some(&b"two"[..])
        );
    }

    #[test]
    fn forgets_the_password_and_the_names_the_router_gave_but_not_other_names() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_sightings(
                &[Sighting {
                    mac: PHONE,
                    ips: vec!["192.168.1.9".parse().unwrap()],
                    confirmed: true,
                    is_this_pc: false,
                }],
                at(10),
            )
            .unwrap();
        let hint = |source, name: &str| DeviceHint {
            ip: "192.168.1.9".parse().unwrap(),
            source,
            name: Some(name.to_owned()),
            model: None,
            services: Vec::new(),
        };
        store
            .record_hints(
                &[
                    (PHONE, hint(HintSource::Router, "Galaxy-S23")),
                    (PHONE, hint(HintSource::Mdns, "Galaxy S23")),
                ],
                at(11),
            )
            .unwrap();
        store
            .save_router_connection(ConnectorKind::Halny, ROUTER, "apiuser", b"sealed", at(12))
            .unwrap();

        assert!(store.forget_router().unwrap());

        assert_eq!(store.router_connection().unwrap(), None);
        assert_eq!(store.router_password_sealed().unwrap(), None);
        let devices = store.list_devices().unwrap();
        let details: Vec<(HintSource, Option<String>)> = devices
            .iter()
            .flat_map(|device| &device.details)
            .map(|detail| (detail.source, detail.name.clone()))
            .collect();
        assert_eq!(details, [(HintSource::Mdns, Some("Galaxy S23".to_owned()))]);
    }

    #[test]
    fn ignores_a_router_of_a_kind_it_does_not_know() {
        let store = Store::open_in_memory().unwrap();
        store
            .connection()
            .execute(
                "INSERT INTO router_connection \
                 (id, connector, router_mac, user_name, password_sealed, created_ms) \
                 VALUES (1, 'future', '54:db:a2:92:15:a0', 'u', x'00', 1)",
                [],
            )
            .unwrap();
        assert_eq!(store.router_connection().unwrap(), None);
    }

    #[test]
    fn refuses_a_second_row_and_a_name_with_no_text() {
        let store = Store::open_in_memory().unwrap();
        let connection = store.connection();
        assert!(
            connection
                .execute(
                    "INSERT INTO router_connection \
                     (id, connector, router_mac, user_name, password_sealed, created_ms) \
                     VALUES (2, 'halny', 'aa', 'u', x'00', 1)",
                    [],
                )
                .is_err()
        );
        assert!(
            connection
                .execute(
                    "INSERT INTO router_connection \
                     (id, connector, router_mac, user_name, password_sealed, created_ms) \
                     VALUES (1, '', 'aa', 'u', x'00', 1)",
                    [],
                )
                .is_err()
        );
    }
}
