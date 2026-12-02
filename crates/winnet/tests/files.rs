//! Tests of the file permission helpers against the real Windows APIs.
//!
//! The tests do not run elevated, so a folder that only administrators may reach cannot be
//! used for anything else after it is made. The permissions are read back as SDDL text,
//! which does not depend on the language of Windows.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use spiderred_winnet::files::{Readers, create_private_folder, write_file};

/// A new empty folder for one test, removed at the end.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("spiderred-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // The folder under test may have been locked against us. Its owner can always
        // change who may reach it, so give ourselves access back before cleaning up.
        // A folder made inside does not inherit from this one, so each needs its own grant.
        if let Ok(user) = std::env::var("USERNAME") {
            let inside = std::fs::read_dir(&self.0)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path());
            for path in std::iter::once(self.0.clone()).chain(inside) {
                let _ = Command::new("icacls")
                    .arg(path)
                    .arg("/grant")
                    .arg(format!("{user}:(OI)(CI)F"))
                    .output();
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The permissions of `path` as SDDL text, for example `D:P(A;;FA;;;SY)`.
fn sddl(path: &Path) -> String {
    // Tests run side by side, so every call needs its own scratch file.
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let saved = std::env::temp_dir().join(format!(
        "spiderred-acl-{}-{}.txt",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let status = Command::new("icacls")
        .arg(path)
        .arg("/save")
        .arg(&saved)
        .output()
        .expect("icacls runs");
    assert!(status.status.success(), "icacls failed");
    let bytes = std::fs::read(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    // UTF-16, two lines: the name, then the SDDL.
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let text = String::from_utf16_lossy(&units);
    text.lines()
        .find(|line| line.starts_with("D:"))
        .unwrap_or_default()
        .to_owned()
}

fn entries(sddl: &str) -> usize {
    sddl.matches("(A;").count()
}

#[test]
fn limits_a_folder_to_the_system_and_administrators() {
    let parent = TempFolder::new("folder");
    let folder = parent.0.join("data");
    create_private_folder(&folder).unwrap();
    // A second call on an existing folder works too.
    create_private_folder(&folder).unwrap();

    let text = sddl(&folder);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(text.contains(";;;SY)"), "{text}");
    assert!(text.contains(";;;BA)"), "{text}");
    assert_eq!(entries(&text), 2, "{text}");
    // What is made inside inherits this.
    assert!(text.contains("OICI"), "{text}");
}

#[test]
fn writes_a_file_that_signed_in_users_may_read() {
    let folder = TempFolder::new("shared");
    let file = folder.0.join("endpoint.json");

    write_file(&file, b"first", Readers::SignedInUsers).unwrap();
    write_file(&file, b"second", Readers::SignedInUsers).unwrap();

    // This test runs as a signed-in user, so it can read the file.
    assert_eq!(std::fs::read(&file).unwrap(), b"second");
    let text = sddl(&file);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(text.contains(";;;IU)"), "{text}");
    assert!(text.contains(";;;SY)"), "{text}");
    assert!(text.contains(";;;BA)"), "{text}");
    assert_eq!(entries(&text), 3, "{text}");
}

#[test]
fn writes_a_file_that_only_administrators_may_read() {
    let folder = TempFolder::new("private");
    let file = folder.0.join("secret.txt");

    write_file(&file, b"secret", Readers::Administrators).unwrap();

    let text = sddl(&file);
    assert!(text.starts_with("D:P"), "{text}");
    assert!(!text.contains(";;;IU)"), "{text}");
    assert_eq!(entries(&text), 2, "{text}");
}
