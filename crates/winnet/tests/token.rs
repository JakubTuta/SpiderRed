//! Who is on the other end of a loopback connection (ADR-030). Needs no rights: the test makes a
//! connection to itself and asks about it.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};

use spiderred_core::net_source::{CallerCheck, CallerRights, NetReader, ProgramBlocker};
use spiderred_winnet::WinNetSource;

/// A connection from this test to itself: the client's end and the server's end.
fn connection() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    (client, server)
}

#[test]
fn finds_this_program_at_the_other_end_of_its_own_connection() {
    let (client, server) = connection();
    let from = client.local_addr().unwrap();
    let to = client.peer_addr().unwrap();
    let rights = WinNetSource::new().caller_rights(from, to).unwrap();
    // Whether this account is an administrator depends on who runs the test. Either way the
    // program is found.
    assert!(
        matches!(rights, CallerRights::Administrator | CallerRights::Standard),
        "{rights:?}"
    );
    drop(server);
}

#[test]
fn gives_the_same_answer_for_either_end_of_a_connection_inside_one_program() {
    let (client, server) = connection();
    let source = WinNetSource::new();
    let from_client = source
        .caller_rights(client.local_addr().unwrap(), client.peer_addr().unwrap())
        .unwrap();
    let from_server = source
        .caller_rights(server.local_addr().unwrap(), server.peer_addr().unwrap())
        .unwrap();
    assert_eq!(from_client, from_server);
}

#[test]
fn knows_nothing_about_a_connection_that_does_not_exist() {
    let nowhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
    let also_nowhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 2));
    let rights = WinNetSource::new()
        .caller_rights(nowhere, also_nowhere)
        .unwrap();
    assert_eq!(rights, CallerRights::Unknown);
}

#[test]
fn reports_each_program_file_it_met_only_once() {
    let source = WinNetSource::new();
    // The connection table names this very program, so its file is met by the first look.
    let (_client, _server) = connection();
    source.connections().unwrap();
    let first = source.program_paths().unwrap();
    assert!(
        first
            .iter()
            .any(|found| found.path.to_lowercase().ends_with(".exe")),
        "{first:?}"
    );
    source.connections().unwrap();
    let second = source.program_paths().unwrap();
    assert!(
        second.iter().all(|again| !first.contains(again)),
        "a file is reported once: {second:?}"
    );
}
