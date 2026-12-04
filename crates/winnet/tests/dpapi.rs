//! Sealing a secret with Windows data protection (ADR-035). Needs no rights: the same account
//! seals and opens.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use spiderred_core::net_source::NetSource;
use spiderred_winnet::WinNetSource;

#[test]
fn opens_what_it_sealed() {
    let source = WinNetSource::new();
    let sealed = source.protect_secret(b"15A0APIpass").unwrap();
    assert_eq!(source.unprotect_secret(&sealed).unwrap(), b"15A0APIpass");
}

#[test]
fn keeps_the_secret_out_of_what_it_stores() {
    let source = WinNetSource::new();
    let sealed = source.protect_secret(b"correct horse battery").unwrap();
    assert!(
        !sealed
            .windows(b"horse".len())
            .any(|window| window == b"horse"),
        "the sealed bytes must not hold the secret"
    );
    assert!(sealed.len() > b"correct horse battery".len());
}

#[test]
fn seals_the_same_secret_twice_in_two_ways() {
    let source = WinNetSource::new();
    let first = source.protect_secret(b"same").unwrap();
    let second = source.protect_secret(b"same").unwrap();
    assert_ne!(first, second, "each seal has its own salt");
}

#[test]
fn refuses_bytes_that_were_not_sealed() {
    let source = WinNetSource::new();
    assert!(source.unprotect_secret(b"plain text").is_err());
    assert!(source.unprotect_secret(b"").is_err());
    let mut sealed = source.protect_secret(b"secret").unwrap();
    let middle = sealed.len() / 2;
    sealed[middle] ^= 0xFF;
    assert!(
        source.unprotect_secret(&sealed).is_err(),
        "a changed copy must not open"
    );
}

#[test]
fn refuses_a_secret_that_is_too_long() {
    let source = WinNetSource::new();
    assert!(source.protect_secret(&vec![b'a'; 5000]).is_err());
}

#[test]
fn seals_an_empty_secret() {
    let source = WinNetSource::new();
    let sealed = source.protect_secret(b"").unwrap();
    assert!(source.unprotect_secret(&sealed).unwrap().is_empty());
}
