//! Program blocks on the real Windows Filtering Platform (ADR-031).
//!
//! The first test runs anywhere: without administrator rights Windows refuses, and the source
//! says so. The second needs an **elevated** shell and the internet, and is run by hand and by
//! the release workflow:
//!
//! ```text
//! cargo test -p spiderred-winnet --test wfp -- --ignored --test-threads=1
//! ```
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use spiderred_core::net_source::{NetSourceError, ProgramBlockStatus, ProgramBlocker};
use spiderred_winnet::WinNetSource;

/// A copy of a program in a folder that is not protected, so a block on it is allowed. The
/// copy is removed when the value is dropped.
struct Copy {
    folder: PathBuf,
    file: PathBuf,
}

impl Copy {
    fn of(source: &str, name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("spiderred-wfp-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        std::fs::copy(source, &file).unwrap();
        Self { folder, file }
    }

    fn path(&self) -> String {
        self.file.to_string_lossy().into_owned()
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn system_file(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    Path::new(&root)
        .join("System32")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn says_so_instead_of_blocking_when_windows_refuses() {
    let copy = Copy::of(&system_file("curl.exe"), "any-program.exe");
    let source = WinNetSource::new();
    match source.set_program_blocks(&[copy.path()]) {
        // An elevated shell is allowed to. Let go again.
        Ok(report) => {
            assert_eq!(report.applied(), 1);
            let after = source.set_program_blocks(&[]).unwrap();
            assert!(after.outcomes.is_empty());
        }
        Err(NetSourceError::Os { operation, code }) => {
            // ERROR_ACCESS_DENIED, from the first call that changes anything.
            assert_eq!(code, 5, "{operation}");
        }
        Err(other) => panic!("unexpected: {other}"),
    }
}

/// Runs a copy of `curl` against `url`. Returns its exit code. 0 means the page came.
fn fetch(curl: &Copy, url: &str) -> i32 {
    Command::new(&curl.file)
        .args(["--silent", "--output", "NUL", "--max-time", "8", url])
        .stdin(Stdio::null())
        .status()
        .unwrap()
        .code()
        .unwrap()
}

#[test]
#[ignore = "needs an elevated shell and the internet"]
fn blocks_a_program_by_its_file_and_lets_go_when_asked_or_when_the_session_ends() {
    let curl = Copy::of(&system_file("curl.exe"), "spiderred-test-curl.exe");
    let internet = "http://1.1.1.1/";
    assert_eq!(
        fetch(&curl, internet),
        0,
        "this test needs the internet, and the copy must work before it is blocked"
    );

    let source = WinNetSource::new();
    let report = source.set_program_blocks(&[curl.path()]).unwrap();
    assert_eq!(report.applied(), 1, "{report:?}");

    // Blocked: the connection is refused at once, not after a wait.
    let started = Instant::now();
    assert_ne!(fetch(&curl, internet), 0, "the program was not stopped");
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "a block refuses at once"
    );

    // Traffic that stays on this PC is not blocked.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let mut child = Command::new(&curl.file)
        .args(["--silent", "--output", "NUL", "--max-time", "4", &url])
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut reached = false;
    while Instant::now() < deadline {
        if listener.accept().is_ok() {
            reached = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(reached, "a connection to this PC must not be blocked");

    // A change that keeps the file blocked changes nothing, and an empty set lets go.
    assert_eq!(
        source.set_program_blocks(&[curl.path()]).unwrap().applied(),
        1
    );
    source.set_program_blocks(&[]).unwrap();
    assert_eq!(fetch(&curl, internet), 0, "the block was not lifted");

    // Blocked again, then the source goes away: Windows lets go by itself.
    source.set_program_blocks(&[curl.path()]).unwrap();
    assert_ne!(fetch(&curl, internet), 0);
    drop(source);
    assert_eq!(
        fetch(&curl, internet),
        0,
        "the block outlived the session that held it"
    );
}

#[test]
#[ignore = "needs an elevated shell"]
fn reports_protected_and_missing_files_without_blocking_them() {
    let source = WinNetSource::new();
    let protected = system_file("curl.exe");
    let missing = r"C:\spiderred-test-nothing-here\gone.exe".to_owned();
    let report = source
        .set_program_blocks(&[protected.clone(), missing.clone()])
        .unwrap();
    let status_of = |path: &str| {
        report
            .outcomes
            .iter()
            .find(|outcome| outcome.path == path)
            .map(|outcome| outcome.status)
    };
    assert_eq!(status_of(&protected), Some(ProgramBlockStatus::Protected));
    assert_eq!(status_of(&missing), Some(ProgramBlockStatus::Missing));
    assert_eq!(report.applied(), 0);
    source.set_program_blocks(&[]).unwrap();
}

/// The 8.3 name of a file, as an old program or a hosted runner (`RUNNER~1`) spells it.
fn short_path(file: &Path) -> String {
    let script = format!(
        "(New-Object -ComObject Scripting.FileSystemObject).GetFile('{}').ShortPath",
        file.display()
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
#[ignore = "needs an elevated shell and the internet"]
fn blocks_a_program_that_is_named_by_its_short_path() {
    // Windows matches a program by its long path. A block on the short spelling must still bite.
    let curl = Copy::of(
        &system_file("curl.exe"),
        "spiderred-test-curl-short-name.exe",
    );
    let short = short_path(&curl.file);
    assert!(
        short.contains('~'),
        "the file has no short name here: {short}"
    );
    let internet = "http://1.1.1.1/";
    assert_eq!(fetch(&curl, internet), 0, "this test needs the internet");

    let source = WinNetSource::new();
    let report = source.set_program_blocks(&[short]).unwrap();
    assert_eq!(report.applied(), 1, "{report:?}");
    assert_ne!(fetch(&curl, internet), 0, "the program was not stopped");
    source.set_program_blocks(&[]).unwrap();
}

#[test]
#[ignore = "needs an elevated shell and the internet"]
fn cuts_a_connection_that_was_open_before_the_block_came() {
    // A slow download that is still running when the block arrives. Windows is meant to check
    // such a flow again and refuse it. If it did not, the block would only stop
    // connections made after it.
    let curl = Copy::of(&system_file("curl.exe"), "spiderred-test-curl-open.exe");
    let mut child = Command::new(&curl.file)
        .args([
            "--silent",
            "--output",
            "NUL",
            "--limit-rate",
            "100k",
            "--max-time",
            "40",
            "https://speed.cloudflare.com/__down?bytes=20000000",
        ])
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        child.try_wait().unwrap().is_none(),
        "the download must be running before the block (this test needs the internet)"
    );

    let source = WinNetSource::new();
    let report = source.set_program_blocks(&[curl.path()]).unwrap();
    assert_eq!(report.applied(), 1, "{report:?}");

    // The open connection must end soon after, long before its own 40 seconds are up.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ended = false;
    while Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();
    source.set_program_blocks(&[]).unwrap();
    assert!(
        ended,
        "a connection that was open before the block kept running"
    );
}
