//! The live view of the network, and detecting what changed between two views.

use crate::api::{Connection, ConnectionAbout, Device, NetworkSummary, TrafficList};

/// Everything the UI shows, as of one poll.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveState {
    /// Network summary.
    pub network: NetworkSummary,
    /// Known devices.
    pub devices: Vec<Device>,
    /// Active connections.
    pub connections: Vec<Connection>,
    /// Plain words for the programs and websites of `connections`.
    pub connection_about: ConnectionAbout,
    /// How fast each program uses the network.
    pub traffic: TrafficList,
}

/// A kind of data the UI can refetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Resource {
    /// `GET /api/v1/network`.
    Network,
    /// `GET /api/v1/devices`.
    Devices,
    /// `GET /api/v1/connections`.
    Connections,
    /// `GET /api/v1/traffic`.
    Traffic,
    /// `GET /api/v1/history/*`. Not part of [`LiveState`]: sent when history is written, trimmed
    /// or deleted.
    History,
    /// `GET /api/v1/lookups`. Not part of [`LiveState`]: sent when the DNS sensor changes state
    /// or a device asks through it for the first time.
    Lookups,
    /// `GET /api/v1/blocking`, `/rules` and `/changes`. Not part of [`LiveState`]: sent when a
    /// rule, the pause or the state of blocking changes.
    Blocking,
    /// `GET /api/v1/router`. Not part of [`LiveState`]: sent when the router connector connects,
    /// is forgotten, or its state changes.
    Router,
    /// `GET /api/v1/quality`. Not part of [`LiveState`]: sent after every round of echo requests.
    Quality,
    /// `GET /api/v1/speed-tests`. Not part of [`LiveState`]: sent when a test is saved or the
    /// history is deleted.
    SpeedTests,
    /// `GET /api/v1/feed`. Not part of [`LiveState`]: sent when lines were added, at most twice
    /// a second.
    Feed,
}

impl Resource {
    /// Server-sent event name, `<resource>.changed`.
    pub const fn event_name(self) -> &'static str {
        match self {
            Self::Network => "network.changed",
            Self::Devices => "devices.changed",
            Self::Connections => "connections.changed",
            Self::Traffic => "traffic.changed",
            Self::History => "history.changed",
            Self::Lookups => "lookups.changed",
            Self::Blocking => "blocking.changed",
            Self::Router => "router.changed",
            Self::Quality => "quality.changed",
            Self::SpeedTests => "speed-tests.changed",
            Self::Feed => "feed.changed",
        }
    }
}

/// Which resources differ between two live states.
pub fn changed_resources(previous: &LiveState, next: &LiveState) -> Vec<Resource> {
    let mut changed = Vec::new();
    if previous.network != next.network {
        changed.push(Resource::Network);
    }
    if previous.devices != next.devices {
        changed.push(Resource::Devices);
    }
    if previous.connections != next.connections
        || previous.connection_about != next.connection_about
    {
        changed.push(Resource::Connections);
    }
    if previous.traffic != next.traffic {
        changed.push(Resource::Traffic);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::RemoteKind;

    fn connection() -> Connection {
        Connection {
            program: "chrome".into(),
            process_id: 1,
            local_address: "192.168.1.2".into(),
            local_port: 1000,
            remote_address: "8.8.8.8".into(),
            remote_port: 443,
            remote_kind: RemoteKind::Internet,
            remote_name: "Internet".into(),
            service: None,
        }
    }

    #[test]
    fn reports_nothing_when_equal() {
        let state = LiveState::default();
        assert!(changed_resources(&state, &state.clone()).is_empty());
    }

    #[test]
    fn reports_only_resources_that_changed() {
        let before = LiveState::default();
        let mut after = before.clone();
        after.connections.push(connection());
        assert_eq!(
            changed_resources(&before, &after),
            vec![Resource::Connections]
        );

        after.network.connected = true;
        assert_eq!(
            changed_resources(&before, &after),
            vec![Resource::Network, Resource::Connections]
        );
    }

    #[test]
    fn reports_connections_when_only_their_words_changed() {
        let before = LiveState::default();
        let mut after = before.clone();
        after.connection_about.programs.insert(
            "chrome".to_owned(),
            crate::directory::about_program("chrome").unwrap(),
        );
        assert_eq!(
            changed_resources(&before, &after),
            vec![Resource::Connections]
        );
    }

    #[test]
    fn event_names_follow_convention() {
        assert_eq!(Resource::Devices.event_name(), "devices.changed");
        assert_eq!(Resource::History.event_name(), "history.changed");
        assert_eq!(Resource::Lookups.event_name(), "lookups.changed");
        assert_eq!(Resource::Blocking.event_name(), "blocking.changed");
    }
}
