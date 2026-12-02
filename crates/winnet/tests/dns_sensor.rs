//! The Windows side of the DNS sensor (ADR-027): the ports, the firewall rules and the facts
//! the health page warns about.
//!
//! Changing the firewall needs administrator rights, so that test only runs on request, from an
//! elevated shell: `cargo test -p spiderred-winnet --test dns_sensor -- --ignored`.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::Ipv4Addr;
use std::process::Command;

use spiderred_core::net_source::NetSource;
use spiderred_winnet::{WinNetSource, remove_dns_firewall_rules};

const UDP_RULE: &str = "SpiderRed name lookups (UDP)";
const TCP_RULE: &str = "SpiderRed name lookups (TCP)";

fn rule_exists(name: &str) -> bool {
    Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule"])
        .arg(format!("name={name}"))
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn reads_the_host_facts_without_failing() {
    let facts = WinNetSource::new().host_facts().unwrap();
    // Every fact may be unknown, but a reading never fails and never invents a sleep time.
    if let Some(after) = facts.sleep_after {
        assert!(after.as_secs() < 365 * 24 * 3600);
    }
}

#[test]
fn refuses_to_open_port_53_on_an_address_this_pc_does_not_have() {
    // 203.0.113.0/24 is reserved for documentation, so no adapter owns it.
    let result = WinNetSource::new().open_dns_listener(Ipv4Addr::new(203, 0, 113, 5));
    assert!(result.is_err());
}

#[test]
#[ignore = "needs an elevated shell"]
fn adds_and_removes_the_firewall_rules() {
    let source = WinNetSource::new();
    source.set_dns_firewall(true).unwrap();
    assert!(rule_exists(UDP_RULE), "the UDP rule is there");
    assert!(rule_exists(TCP_RULE), "the TCP rule is there");

    // Opening again replaces the rules instead of adding a second pair.
    source.set_dns_firewall(true).unwrap();
    source.set_dns_firewall(false).unwrap();
    assert!(!rule_exists(UDP_RULE));
    assert!(!rule_exists(TCP_RULE));

    // Closing when nothing is open is not an error.
    remove_dns_firewall_rules().unwrap();
}
