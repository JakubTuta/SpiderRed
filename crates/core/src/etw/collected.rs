//! What a trace session has collected between two readings: bytes per process and remote
//! address, and finished name lookups. The Windows callback only hands events in, so the rules
//! (what is left out, what is capped) are tested here without Windows.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

use super::dns_client::DnsAnswer;
use super::kernel_network::{Direction, FlowBytes};

/// The most finished lookups kept between two readings. A reading comes every few seconds, so
/// this is far more than a PC makes in that time.
pub(crate) const MAX_PENDING_LOOKUPS: usize = 4_000;

/// The most (process, remote address) pairs kept between two readings (ADR-023). Bytes beyond it
/// are counted for the process under the unspecified address, so totals stay right.
pub(crate) const MAX_FLOWS: usize = 8_192;

/// What a process moved to or from one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    /// The process.
    pub pid: u32,
    /// The address on the other side, or `0.0.0.0` for the flows beyond [`MAX_FLOWS`].
    pub remote: IpAddr,
    /// Bytes the process sent.
    pub sent: u64,
    /// Bytes the process received.
    pub received: u64,
}

#[derive(Debug, Default, Clone, Copy)]
struct Bytes {
    sent: u64,
    received: u64,
}

/// The bytes and lookups that arrived since the last reading.
#[derive(Debug, Default)]
pub struct Collected {
    bytes: HashMap<(u32, IpAddr), Bytes>,
    lookups: Vec<DnsAnswer>,
}

impl Collected {
    /// Adds the bytes of one event. A program talking to another on this PC is not network use
    /// and is left out.
    pub fn add_flow(&mut self, flow: &FlowBytes) {
        if flow.is_loopback() {
            return;
        }
        let remote = flow.remote();
        let key = if self.bytes.len() < MAX_FLOWS || self.bytes.contains_key(&(flow.pid, remote)) {
            (flow.pid, remote)
        } else {
            (flow.pid, IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        };
        let entry = self.bytes.entry(key).or_default();
        let bytes = u64::from(flow.bytes);
        match flow.direction {
            Direction::Sent => entry.sent = entry.sent.saturating_add(bytes),
            Direction::Received => entry.received = entry.received.saturating_add(bytes),
        }
    }

    /// Keeps a finished lookup, unless [`MAX_PENDING_LOOKUPS`] wait already.
    pub fn add_lookup(&mut self, answer: DnsAnswer) {
        if self.lookups.len() < MAX_PENDING_LOOKUPS {
            self.lookups.push(answer);
        }
    }

    /// What every process moved since the last call.
    pub fn take_bytes(&mut self) -> Vec<Moved> {
        std::mem::take(&mut self.bytes)
            .into_iter()
            .map(|((pid, remote), bytes)| Moved {
                pid,
                remote,
                sent: bytes.sent,
                received: bytes.received,
            })
            .collect()
    }

    /// The lookups that finished since the last call.
    pub fn take_lookups(&mut self) -> Vec<DnsAnswer> {
        std::mem::take(&mut self.lookups)
    }
}

#[cfg(test)]
mod tests {
    use super::super::kernel_network::Transport;
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn flow(pid: u32, direction: Direction, bytes: u32, local: &str, remote: &str) -> FlowBytes {
        let (source, destination) = match direction {
            Direction::Sent => (ip(local), ip(remote)),
            Direction::Received => (ip(remote), ip(local)),
        };
        FlowBytes {
            pid,
            transport: Transport::Tcp,
            direction,
            bytes,
            source,
            destination,
        }
    }

    fn sorted(mut moved: Vec<Moved>) -> Vec<Moved> {
        moved.sort_by_key(|m| (m.pid, m.remote));
        moved
    }

    #[test]
    fn adds_up_what_a_process_sent_and_received_to_one_address() {
        let mut collected = Collected::default();
        collected.add_flow(&flow(
            7,
            Direction::Sent,
            100,
            "192.168.1.5",
            "93.184.216.34",
        ));
        collected.add_flow(&flow(
            7,
            Direction::Sent,
            50,
            "192.168.1.5",
            "93.184.216.34",
        ));
        collected.add_flow(&flow(
            7,
            Direction::Received,
            4_000,
            "192.168.1.5",
            "93.184.216.34",
        ));
        collected.add_flow(&flow(
            8,
            Direction::Received,
            9,
            "192.168.1.5",
            "93.184.216.34",
        ));

        assert_eq!(
            sorted(collected.take_bytes()),
            [
                Moved {
                    pid: 7,
                    remote: ip("93.184.216.34"),
                    sent: 150,
                    received: 4_000
                },
                Moved {
                    pid: 8,
                    remote: ip("93.184.216.34"),
                    sent: 0,
                    received: 9
                },
            ]
        );
    }

    #[test]
    fn starts_again_after_each_reading() {
        let mut collected = Collected::default();
        collected.add_flow(&flow(
            7,
            Direction::Sent,
            100,
            "192.168.1.5",
            "93.184.216.34",
        ));
        assert_eq!(collected.take_bytes().len(), 1);
        assert!(collected.take_bytes().is_empty());
    }

    #[test]
    fn leaves_out_programs_that_talk_to_each_other_on_this_pc() {
        let mut collected = Collected::default();
        collected.add_flow(&flow(7, Direction::Sent, 100, "127.0.0.1", "127.0.0.1"));
        collected.add_flow(&flow(7, Direction::Received, 100, "::1", "::1"));
        collected.add_flow(&flow(7, Direction::Sent, 100, "192.168.1.5", "127.0.0.1"));
        assert!(collected.take_bytes().is_empty());
    }

    #[test]
    fn counts_the_bytes_beyond_the_cap_for_the_process_so_totals_stay_right() {
        let mut collected = Collected::default();
        for n in 0..MAX_FLOWS {
            let remote = format!("10.{}.{}.{}", n / 65_536, (n / 256) % 256, n % 256);
            collected.add_flow(&flow(1, Direction::Sent, 1, "192.168.1.5", &remote));
        }
        // Two more addresses of the same process, and one of another process.
        collected.add_flow(&flow(1, Direction::Sent, 10, "192.168.1.5", "93.184.216.1"));
        collected.add_flow(&flow(
            1,
            Direction::Received,
            20,
            "192.168.1.5",
            "93.184.216.2",
        ));
        collected.add_flow(&flow(2, Direction::Sent, 5, "192.168.1.5", "93.184.216.3"));
        // An address that is kept already still counts for itself.
        collected.add_flow(&flow(1, Direction::Sent, 7, "192.168.1.5", "10.0.0.0"));

        let moved = collected.take_bytes();
        assert_eq!(
            moved.len(),
            MAX_FLOWS + 2,
            "the cap, and one entry for each of the two processes over it"
        );
        let other = moved.iter().find(|m| m.pid == 2).unwrap();
        assert_eq!(other.remote, ip("0.0.0.0"));
        assert_eq!(other.sent, 5);
        let rest = moved
            .iter()
            .find(|m| m.pid == 1 && m.remote == ip("0.0.0.0"))
            .unwrap();
        assert_eq!((rest.sent, rest.received), (10, 20));
        let kept = moved.iter().find(|m| m.remote == ip("10.0.0.0")).unwrap();
        assert_eq!(kept.sent, 1 + 7);
        let total: u64 = moved.iter().map(|m| m.sent + m.received).sum();
        assert_eq!(total, u64::try_from(MAX_FLOWS).unwrap() + 10 + 20 + 5 + 7);
    }

    #[test]
    fn does_not_overflow_on_huge_counts() {
        let mut collected = Collected::default();
        for _ in 0..3 {
            collected.add_flow(&flow(
                7,
                Direction::Sent,
                u32::MAX,
                "192.168.1.5",
                "93.184.216.34",
            ));
        }
        let moved = collected.take_bytes();
        assert_eq!(moved[0].sent, 3 * u64::from(u32::MAX));
    }

    #[test]
    fn keeps_a_limited_number_of_lookups() {
        let mut collected = Collected::default();
        for n in 0..MAX_PENDING_LOOKUPS + 10 {
            collected.add_lookup(DnsAnswer {
                pid: 1,
                name: format!("host{n}.example"),
                addresses: vec![ip("93.184.216.34")],
            });
        }
        let lookups = collected.take_lookups();
        assert_eq!(lookups.len(), MAX_PENDING_LOOKUPS);
        assert_eq!(lookups[0].name, "host0.example", "the oldest stay");
        assert!(collected.take_lookups().is_empty());
    }
}
