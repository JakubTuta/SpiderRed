//! Traffic per program from the real trace session (ADR-021).
//!
//! Starting the session needs administrator rights. Without them the source must say that
//! traffic is unavailable and carry on. The second test only runs on request, from an
//! elevated shell: `cargo test -p spiderred-winnet --test etw -- --ignored`.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use spiderred_core::net_source::{NetReader, TrafficReading};
use spiderred_winnet::WinNetSource;

/// The trace session is named after the path of the program, and a source that finds one by
/// that name stops it.
/// Tests that run side by side would stop each other's session, so each takes this first.
static ONE_SESSION: Mutex<()> = Mutex::new(());

fn one_session() -> MutexGuard<'static, ()> {
    ONE_SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn answers_even_when_it_may_not_trace() {
    let _only = one_session();
    let source = WinNetSource::new();
    // Either it traces, or it says it cannot. It never fails.
    let first = source.program_traffic().unwrap();
    let second = source.program_traffic().unwrap();
    assert_eq!(
        matches!(first, TrafficReading::Unavailable),
        matches!(second, TrafficReading::Unavailable),
        "a session that started stays up"
    );
}

#[test]
#[ignore = "needs an elevated shell and internet access"]
fn counts_the_bytes_this_test_moves() {
    let _only = one_session();
    let source = WinNetSource::new();
    let TrafficReading::Counters(_) = source.program_traffic().unwrap() else {
        panic!("the trace session did not start: run this from an elevated shell");
    };

    // About 1 KB goes out and a little more comes back.
    // The web server now and then answers nothing at all, so a try that comes back empty is
    // repeated (the bytes of every try are counted, which the checks below allow for).
    let (stream, answer) = (0..3)
        .find_map(|_| {
            let mut stream = TcpStream::connect(("example.com", 80)).ok()?;
            stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
            stream
                .write_all(b"GET / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n")
                .ok()?;
            let mut answer = Vec::new();
            let _ = stream.read_to_end(&mut answer);
            (!answer.is_empty()).then_some((stream, answer))
        })
        .expect("example.com answered in three tries");

    // Events reach the reader about a second after they happen.
    std::thread::sleep(Duration::from_secs(3));
    let TrafficReading::Counters(programs) = source.program_traffic().unwrap() else {
        panic!("the trace session ended");
    };
    let mine: Vec<_> = programs
        .iter()
        .filter(|program| program.pid == std::process::id())
        .collect();
    assert!(!mine.is_empty(), "this process shows up in {programs:?}");
    let sent: u64 = mine.iter().map(|program| program.sent).sum();
    let received: u64 = mine.iter().map(|program| program.received).sum();
    assert!(sent > 0, "{mine:?}");
    assert!(received >= u64::try_from(answer.len()).unwrap(), "{mine:?}");

    // ADR-023: the remote address of the flow is the server this test talked to, for sent and
    // received bytes alike. If this fails, the direction of the event fields is the other way
    // round and `FlowBytes::remote` needs fixing.
    let server = stream.peer_addr().unwrap().ip();
    let to_server: Vec<_> = mine
        .iter()
        .filter(|program| program.remote == server)
        .collect();
    assert!(
        to_server.iter().any(|program| program.sent > 0),
        "no sent bytes for {server} in {mine:?}"
    );
    assert!(
        to_server.iter().any(|program| program.received > 0),
        "no received bytes for {server} in {mine:?}"
    );
}

#[test]
#[ignore = "needs internet access"]
fn sees_the_name_lookups_this_test_makes() {
    let _only = one_session();
    let source = WinNetSource::new();
    // The first call starts the session. Lookups need no administrator rights.
    let _ = source.dns_answers().unwrap();

    let addresses: Vec<_> = ("example.org", 80).to_socket_addrs().unwrap().collect();
    assert!(!addresses.is_empty());

    // Events reach the reader about a second after they happen, and later on a busy machine.
    // Each call hands over only what is new, so the answers are collected.
    let mut answers = Vec::new();
    let found = (0..15).find_map(|_| {
        std::thread::sleep(Duration::from_secs(1));
        answers.extend(source.dns_answers().unwrap());
        answers
            .iter()
            .find(|answer| answer.pid == std::process::id() && answer.name == "example.org")
            .cloned()
    });
    let mine = found.unwrap_or_else(|| panic!("no lookup of example.org in {answers:?}"));
    assert!(
        addresses
            .iter()
            .any(|address| mine.addresses.contains(&address.ip().to_canonical())),
        "{mine:?} does not hold any of {addresses:?}"
    );
}
