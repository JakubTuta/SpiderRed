//! The home network: the router's hardware address on the network SpiderRed may search.

use jiff::Timestamp;
use rusqlite::{OptionalExtension, params};
use spiderred_core::model::MacAddress;

use crate::error::StoreError;
use crate::store::Store;

impl Store {
    /// The router's hardware address on the home network, if one is remembered.
    pub fn home_gateway(&self) -> Result<Option<MacAddress>, StoreError> {
        let text: Option<String> = self
            .connection()
            .query_row(
                "SELECT gateway_mac FROM home_network WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        text.map(|text| {
            text.parse()
                .map_err(|_| StoreError::Corrupt("bad home router address".to_owned()))
        })
        .transpose()
    }

    /// Remembers `gateway` as the home network's router, replacing the one before it.
    pub fn set_home_gateway(&self, gateway: MacAddress, now: Timestamp) -> Result<(), StoreError> {
        self.connection().execute(
            "INSERT INTO home_network (id, gateway_mac, saved_ms) VALUES (1, ?1, ?2) \
             ON CONFLICT (id) DO UPDATE SET \
             gateway_mac = excluded.gateway_mac, saved_ms = excluded.saved_ms",
            params![gateway.to_string(), now.as_millisecond()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: MacAddress = MacAddress::new([0x54, 0xdb, 0xa2, 0x92, 0x15, 0xa0]);
    const OTHER: MacAddress = MacAddress::new([0x10, 0x20, 0x30, 0x40, 0x50, 0x60]);

    fn at(milliseconds: i64) -> Timestamp {
        Timestamp::from_millisecond(milliseconds).unwrap()
    }

    #[test]
    fn remembers_no_home_network_until_one_is_saved() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.home_gateway().unwrap(), None);
    }

    #[test]
    fn keeps_the_home_router_and_replaces_it_when_told_again() {
        let store = Store::open_in_memory().unwrap();
        store.set_home_gateway(HOME, at(1_000)).unwrap();
        assert_eq!(store.home_gateway().unwrap(), Some(HOME));
        store.set_home_gateway(OTHER, at(2_000)).unwrap();
        assert_eq!(store.home_gateway().unwrap(), Some(OTHER));
    }

    #[test]
    fn reports_a_damaged_home_router_instead_of_guessing() {
        let store = Store::open_in_memory().unwrap();
        store
            .connection()
            .execute(
                "INSERT INTO home_network (id, gateway_mac, saved_ms) VALUES (1, 'nonsense', 0)",
                [],
            )
            .unwrap();
        assert!(matches!(store.home_gateway(), Err(StoreError::Corrupt(_))));
    }
}
